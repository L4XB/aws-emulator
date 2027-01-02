// SPDX-License-Identifier: CC0-1.0

//! What a RUNNING configuration recorder does between calls: it observes the
//! resources of the types it records, writes a configuration item for each one into
//! the inventory, and re-evaluates the Config rules whose scope covers them —
//! recording the verdict each rule places a resource at, and reporting a verdict that
//! CHANGED as a compliance change, and running the remediation a rule's own
//! configuration standing-orders for a resource that change finds non-compliant.
//!
//! An account that holds NO configuration recorder has said nothing about what Config
//! records for it, and still has Config's own discovery of what it holds
//! ([`ComAmazonawsConfigserviceStarlingdoveserviceState::records_resource_type`]) —
//! performed by the reads that report those resources, because no recorder's clock owes a
//! pass there.
//!
//! Neither half needs a call from the caller: a recorder that is recording keeps
//! recording, and "when you create a rule, Config evaluates your resources against
//! the rule automatically" (`PutConfigRule`). So a pass is OWED at an instant
//! ([`RECORDING_PASS_DUE_AFTER`] after the call that made it due) and is performed by
//! the in-process pump [`drive_recorder_clock`] starts — which is what lets a client
//! that consumes only the resulting compliance-change events make no further Config
//! call at all. A caller reading before that instant still sees the state from before
//! the pass, and the pass writes nothing a read could have written. A pass the pump
//! did not perform leaves the account owing it, so nothing it was owed for is lost:
//! starting a recorder observes what it records straight away, and an operation that
//! REPORTS the resources of a type observes that type before it answers
//! ([`materialise_recorded_types`]).
//!
//! What Config OBSERVES, it observes through the owning service's own API, reached
//! over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) exactly as the event
//! publication is, so this crate names no other service crate. A resource type no
//! service of this emulator reports is simply not recorded ([`OBSERVABLE_RESOURCE_TYPES`]),
//! and a rule whose implementation this emulator does not have records no verdict at
//! all rather than a synthesised one ([`MANAGED_RULES`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use super::{
    compliance_change_detail, managed_rule_identifier, publish_service_event_via,
    run_remediation_actions, service_state, stream_recorded_item_changes,
    ComAmazonawsConfigserviceStarlingdoveserviceState, DiscoveredResourceEntry,
    EvaluationResultEntry, RecordedItemChange, RuleParameters, COMPLIANCE_CHANGE_DETAIL_TYPE,
    COMPLIANCE_TYPE_COMPLIANT, COMPLIANCE_TYPE_NON_COMPLIANT, COMPLIANCE_TYPE_NOT_APPLICABLE,
    CONFIG_RULE_STATE_ACTIVE, EVALUATION_MODE_DETECTIVE,
};
use crate::ops::types::{Scope, Source};

/// The resource type Config records an Amazon S3 general purpose bucket under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const S3_BUCKET_RESOURCE_TYPE: &str = "AWS::S3::Bucket";

/// The resource type Config records an Amazon SQS queue under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const SQS_QUEUE_RESOURCE_TYPE: &str = "AWS::SQS::Queue";

/// The resource types this emulator's configuration recorder can OBSERVE: the ones
/// whose service it serves and whose configuration that service's own API reports.
/// A recorder records the intersection of these and the resource types its recording
/// group names, so a recording group of `allSupported` records exactly these — less the
/// GLOBAL types, which such a group covers only when it asks for them
/// ([`super::observed_iam::is_global_resource_type`]).
pub const OBSERVABLE_RESOURCE_TYPES: [&str; 13] = [
    S3_BUCKET_RESOURCE_TYPE,
    SQS_QUEUE_RESOURCE_TYPE,
    super::observed_acm::ACM_CERTIFICATE_RESOURCE_TYPE,
    super::observed_apigatewayv2::APIGATEWAYV2_API_RESOURCE_TYPE,
    super::observed_apigatewayv2::APIGATEWAYV2_STAGE_RESOURCE_TYPE,
    super::observed_ec2::EC2_INSTANCE_RESOURCE_TYPE,
    super::observed_iam::IAM_ROLE_RESOURCE_TYPE,
    super::observed_iam::IAM_POLICY_RESOURCE_TYPE,
    super::observed_lambda::LAMBDA_FUNCTION_RESOURCE_TYPE,
    super::observed_lightsail::LIGHTSAIL_STATIC_IP_RESOURCE_TYPE,
    super::observed_lightsail::LIGHTSAIL_BUCKET_RESOURCE_TYPE,
    super::observed_lightsail::LIGHTSAIL_DISK_RESOURCE_TYPE,
    super::observed_lightsail::LIGHTSAIL_CERTIFICATE_RESOURCE_TYPE,
];

/// What ONE observation of a resource type FOUND: the resources it read, and the resources
/// it spoke about and could not read.
///
/// A recorder observes a type by listing it and then reading each resource of it, and the two
/// failures that can follow are not the same thing. A LISTING that could not be read to its
/// end says nothing about what the account holds — every resource past it would look gone —
/// so it is no observation at all, which is the `None` each observer answers for it. One
/// resource the listing reported and a read could not answer for is different: it says
/// nothing about THAT resource, and nothing whatever about the others, which were read. Such
/// a resource is named here instead, so the write it feeds records no item for it and does
/// not report it gone either — while every resource the observation DID read is recorded.
/// One resource nothing can be read about is then one resource's worth of recording lost,
/// rather than the account's: a recorder that stopped recording every resource of a type
/// because one of them was unreadable would leave an account that is recording with nothing
/// recorded at all, and report nothing about why.
#[derive(Debug, Default)]
pub struct ObservedResources {
    /// The resources the observation READ, as the configuration item each one owes.
    pub read: Vec<DiscoveredResourceEntry>,
    /// The ids of the resources the observation SPOKE ABOUT and could not read.
    pub unread: BTreeSet<String>,
}

impl ObservedResources {
    /// An observation that read every resource it spoke about.
    #[must_use]
    pub fn read_in_full(read: Vec<DiscoveredResourceEntry>) -> Self {
        Self {
            read,
            unread: BTreeSet::new(),
        }
    }
}

/// How many of the resources the inventory ALREADY holds a configuration item for one
/// observation re-reads, per resource type.
///
/// What a resource's configuration item records is read from the owning service one
/// resource at a time, so an observation that re-read every resource of a type would cost
/// as many reads as the account holds resources — and every report whose answer is read
/// from that observation ([`materialise_recorded_types`]) would cost it again, which is a
/// Config read whose latency grows without bound with the size of the account it is made
/// in. The already-recorded resources therefore take turns
/// ([`ComAmazonawsConfigserviceStarlingdoveserviceState::observation_resumes_after`]), and
/// so do the resources the inventory holds no item for yet
/// ([`NEW_RESOURCES_READ_PER_OBSERVATION`]).
///
/// CHOSEN, and generous against the accounts this emulator's own suites hold: an account
/// holding no more resources of a type than this is observed in full by every observation,
/// so nothing about a small account changes. A bigger one records a change to an
/// already-recorded resource within as many passes as it takes for that resource's turn to
/// come round, which is Config's own recording latency ("Config typically delivers a
/// configuration item within minutes of a change") rather than a read nobody can afford.
pub const RESOURCES_REFRESHED_PER_OBSERVATION: usize = 20;

/// How many resources the inventory holds NO configuration item for yet one observation of
/// a type reads.
///
/// The companion of [`RESOURCES_REFRESHED_PER_OBSERVATION`], and bounded for the same
/// reason: a resource's configuration item is read from the owning service one resource at
/// a time, so an observation that read EVERY resource new to the inventory would cost as
/// many reads as the account holds resources it has not recorded yet — which in an account
/// holding more than a handful is more than the bound the observation is given
/// ([`INLINE_PASS_ANSWERS_WITHIN`], [`PASS_ANSWERS_WITHIN`]), so the observation is cut off
/// by that bound instead of finishing inside it: the read that performed it then spends the
/// whole bound and still answers without the resources it did not reach.
///
/// The resources new to the inventory are therefore read in TURNS as well: an observation
/// takes this many of them, in the order the type's own listing reports them, and the ones
/// it did not take are read by the observations that follow — the recorder keeps recording,
/// so the next pass falls due a fraction of a second later
/// ([`RECORDING_PASS_DUE_AFTER`]) and takes the next of them, which is how the inventory of
/// a big account is recorded without any one observation costing it. A read ABOUT named
/// resources is bounded by nothing here ([`ObservationPlan::everything`]): those resources
/// are what the request is about, and there are as many of them as the request named.
///
/// CHOSEN, like its companion, and generous against the accounts this emulator's own suites
/// hold: an account with no more unrecorded resources of a type than this records them all
/// in one observation, so nothing about a small account changes.
pub const NEW_RESOURCES_READ_PER_OBSERVATION: usize = 20;

/// Which of the resources ONE observation of a type finds it READS in full: the turn's worth
/// of the resources new to the inventory ([`NEW_RESOURCES_READ_PER_OBSERVATION`]), and the
/// turn's worth of the already-recorded ones ([`RESOURCES_REFRESHED_PER_OBSERVATION`]).
///
/// A resource the plan does not read is still SPOKEN ABOUT by the observation — the listing
/// that reported it is read in full, so a resource that went away is still seen to be gone —
/// it is simply not read, which is the same thing to the write behind it as a resource
/// whose own read could not be answered ([`ObservedResources::unread`]): its held item
/// stands (a resource new to the inventory has none, so nothing is recorded for it yet), and
/// it is reported neither as recorded again nor as gone.
#[derive(Debug)]
pub struct ObservationPlan {
    /// The ids of the resources of this type the inventory already holds an item for.
    ///
    /// Owned rather than borrowed from the inventory, because the observation this plan is
    /// handed to runs with the store's guard RELEASED: it is read while nothing holds the
    /// lock, so it cannot point into the map. It is bounded by the inventory itself
    /// ([`super::DISCOVERED_RESOURCES_KEPT`]) and costs no call into another service.
    held: BTreeSet<String>,
    /// The ids of the held resources this observation re-reads.
    refresh: BTreeSet<String>,
    /// How many resources NEW to the inventory this observation reads
    /// ([`NEW_RESOURCES_READ_PER_OBSERVATION`]).
    new_reads: usize,
    /// The resources new to the inventory this observation has taken a turn for.
    ///
    /// Which resources are new to the inventory is known only once the type has been LISTED,
    /// and the listing is read with the store's guard released, so this observation's turn
    /// is spent as it walks that listing rather than decided with the rest of the plan.
    /// Remembering the ids — instead of counting them — is what makes asking about one
    /// resource twice cost one turn.
    new_reads_taken: ::std::sync::Mutex<BTreeSet<String>>,
}

impl ObservationPlan {
    /// The plan that reads every resource of the type in full: nothing is held, so nothing
    /// is deferred, and no turn bounds the resources new to the inventory. What an
    /// observation about NAMED resources uses — the request is about those resources, so
    /// they are read whatever the inventory holds for them.
    #[must_use]
    pub fn everything() -> Self {
        Self::reading(BTreeSet::new(), BTreeSet::new(), usize::MAX)
    }

    /// The plan that re-reads `refresh` of the resources `held` and reads `new_reads` of the
    /// resources the inventory holds no item for.
    fn reading(held: BTreeSet<String>, refresh: BTreeSet<String>, new_reads: usize) -> Self {
        Self {
            held,
            refresh,
            new_reads,
            new_reads_taken: ::std::sync::Mutex::new(BTreeSet::new()),
        }
    }

    /// Whether this observation reads the resource `resource_id`, TAKING that resource's
    /// turn when it does: a resource the inventory already holds an item for is re-read when
    /// this observation's window covers it, and one it holds none for is read while this
    /// observation's turn for new resources lasts.
    #[must_use]
    pub fn reads(&self, resource_id: &str) -> bool {
        if self.held.contains(resource_id) {
            return self.refresh.contains(resource_id);
        }
        let mut taken = self
            .new_reads_taken
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        if taken.contains(resource_id) {
            return true;
        }
        if taken.len() >= self.new_reads {
            return false;
        }
        taken.insert(resource_id.to_string());
        true
    }
}

/// `name` as a configuration item's `resourceName` carries it, or `None` for a member the
/// owning service did not report or reported empty — which is NO custom name rather than an
/// empty one.
///
/// Shared by every observation beside this one (`super::observed_acm`,
/// `super::observed_apigatewayv2`, `super::observed_lightsail`), so one rule decides what
/// counts as a name whichever service reported it.
pub(super) fn named(name: Option<&str>) -> Option<String> {
    name.filter(|name| !name.is_empty())
        .map(ToString::to_string)
}

/// One instant as a configuration item records it: the date-time spelling every recorded
/// instant is rendered in, or `None` for a member the owning service did not report.
///
/// Shared for the same reason [`named`] is: two observations of the same instant render it
/// the same way.
pub(super) fn instant(at: Option<&::aws_smithy_types::DateTime>) -> Option<String> {
    at.and_then(|at| at.fmt(::aws_smithy_types::date_time::Format::DateTime).ok())
}

/// The queue attributes a configuration item records as an Amazon SQS queue's
/// CONFIGURATION, in the spelling Amazon SQS names them by.
///
/// Source: the attributes `GetQueueAttributes` reports
/// (`com.amazonaws.sqs#QueueAttributeName`), less the ones that are not how the queue is
/// configured: the three `ApproximateNumberOfMessages*` values count the messages the
/// queue HOLDS, and `CreatedTimestamp` and `LastModifiedTimestamp` say when it was created
/// and last changed — none of which is part of how the queue is configured, so recording
/// them would name an instant among the properties a configuration change altered.
///
/// The document is rendered in THIS order, which is the order the names sort in: it is a
/// catalogue rather than the order a client's map happened to hand the attributes over, so
/// two observations of an unchanged queue render the same document.
const RECORDED_QUEUE_ATTRIBUTES: [&str; 16] = [
    "ContentBasedDeduplication",
    "DeduplicationScope",
    "DelaySeconds",
    "FifoQueue",
    "FifoThroughputLimit",
    "KmsDataKeyReusePeriodSeconds",
    "KmsMasterKeyId",
    "MaximumMessageSize",
    "MessageRetentionPeriod",
    "Policy",
    "QueueArn",
    "ReceiveMessageWaitTimeSeconds",
    "RedriveAllowPolicy",
    "RedrivePolicy",
    "SqsManagedSseEnabled",
    "VisibilityTimeout",
];

/// The attribute Amazon SQS reports a queue's own ARN under
/// (`com.amazonaws.sqs#QueueAttributeName`), which is what the queue's configuration item
/// carries as its `arn`. It is one of [`RECORDED_QUEUE_ATTRIBUTES`] as well, because it is
/// part of how the queue is configured.
const QUEUE_ARN_ATTRIBUTE: &str = "QueueArn";

/// How many pages of queues one pass reads before it stops asking for more.
///
/// A HOST bound, like the one on the pages of roles a pass reads: the inventory a pass
/// writes into is bounded ([`super::DISCOVERED_RESOURCES_KEPT`]), so one pass reads at
/// most the pages that can fill it rather than following a token without end.
const MAX_QUEUE_PAGES: usize = 20;

/// How many pages of buckets one pass reads before it stops asking for more; see
/// [`MAX_QUEUE_PAGES`].
const MAX_BUCKET_PAGES: usize = 20;

/// How long after the call that makes one due Config runs the next
/// recording-and-evaluation pass.
///
/// No sentence of the model or of the service's documentation states how long Config
/// takes to record a resource change or to evaluate a rule against it, so this span is
/// CHOSEN: it sits inside the 250–750 ms window this project uses for a transition the
/// clock owes, which keeps the state from before the pass observable to a caller that
/// reads straight after the call that made the pass due.
pub const RECORDING_PASS_DUE_AFTER: Duration = Duration::from_millis(500);

/// The shortest a pump waits before a pass, so a due instant already past still hands
/// the runtime back rather than spinning.
const MIN_PASS_WAIT: Duration = Duration::from_millis(1);

/// How many passes one pump runs before it releases its claim.
///
/// Continuous recording owes a pass for as long as a recorder is recording, so the
/// loop has no natural end; this cap guarantees termination, and the next operation
/// that makes a pass due starts a fresh pump.
const MAX_RECORDING_PASSES: usize = 10_000;

/// How long one pass may run before the pump gives up on it and goes on to the next.
///
/// A HOST bound, like the one on the pages one pass reads ([`MAX_QUEUE_PAGES`]): a pass
/// reads the account's resources through in-process calls into the services that own
/// them, and a call that never answers would otherwise leave the pump holding its lease
/// for good — which is how an account that is recording would stop recording. Many
/// passes' worth of time, so a pass that is merely slow is never given up on.
const PASS_ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// How long the observation a REQUEST performs itself
/// ([`materialise_recorded_types`]) may run before that request is served without it.
///
/// A HOST bound of the same kind as [`PASS_ANSWERS_WITHIN`], and a shorter one because a
/// caller is waiting: a resource read that does not answer delays the request by this
/// much at most, nothing is recorded for what was not observed, and the next request
/// observes again. Shorter than the lease that guards one observation
/// ([`super::PUMP_LEASE_HOLDS_FOR`]), so that lease cannot lapse under an observation
/// still running and let a second one start beside it. Many observations' worth of time,
/// so one that is merely slow — a host running every test of this workspace at once —
/// still finishes.
///
/// It bounds the evaluator invocations a request performs for the same reason
/// (`super::custom_lambda_rule::materialise_delivered_evaluations`): one owed piece of
/// Config's own work, performed for the request whose answer is read from it.
pub(super) const INLINE_PASS_ANSWERS_WITHIN: Duration = Duration::from_secs(12);

/// The most verdict CHANGES one pass records and publishes.
///
/// A pass re-evaluates every rule over every recorded resource in its scope, so the
/// work it can produce is the product of two quotas; this bounds what one pass does,
/// and because a pass that stops early leaves the remaining pairs UNevaluated, the
/// next pass continues where this one stopped rather than losing a verdict.
const MAX_CHANGES_PER_PASS: usize = 200;

/// The versioning status an S3 bucket carries while versioning is ON
/// (`com.amazonaws.s3#BucketVersioningStatus`, whose values are `Enabled` and
/// `Suspended`).
const VERSIONING_STATUS_ENABLED: &str = "Enabled";

/// The versioning status a configuration item records for a bucket whose versioning has
/// never been set.
///
/// Amazon S3 answers `GetBucketVersioning` for such a bucket WITHOUT a status — the member
/// is absent, because the bucket has entered neither of the two states
/// `BucketVersioningStatus` names — while the configuration item records the state the
/// bucket is in, which for versioning never set is `Off`: the third value the recorded
/// versioning block carries beside the two the API returns.
const VERSIONING_STATUS_OFF: &str = "Off";

/// One AWS managed Config rule this emulator evaluates.
///
/// `identifier` is the `SourceIdentifier` Config knows the managed rule by
/// (`Source$SourceIdentifier`: "For Config Managed rules, a predefined identifier from
/// a list"), `resource_type` the type of resource it evaluates — `None` for a rule whose
/// check is about a resource of ANY type, which is then narrowed by the rule's own scope —
/// and `verdict` the `ComplianceType` it places a resource at, computed from what the
/// recorder wrote for that resource and from the rule's own parameters, never from a
/// request.
pub struct ManagedRule {
    /// See [`ManagedRule`].
    pub identifier: &'static str,
    /// See [`ManagedRule`].
    pub resource_type: Option<&'static str>,
    /// See [`ManagedRule`].
    pub verdict: fn(&RecordedSubject<'_>) -> &'static str,
}

/// What a managed rule's check reads about ONE recorded resource: the configuration item
/// the recorder captured for it, the tags that item was recorded with, and the
/// requirements the rule itself states (`ConfigRule$InputParameters`).
///
/// One subject for every entry of [`MANAGED_RULES`], so a rule whose check is about the
/// resource's configuration and one whose check is about its tags are evaluated through
/// the same seam rather than through two catalogues.
pub struct RecordedSubject<'a> {
    /// The configuration item the recorder captured for the resource.
    pub recorded: &'a RecordedConfiguration,
    /// The tags that configuration item was recorded with.
    pub tags: &'a BTreeMap<String, String>,
    /// The requirements the rule states.
    pub parameters: &'a RuleParameters,
}

/// The AWS managed rules this emulator evaluates, each one paired with the member of
/// the recorded configuration item its verdict reads.
///
/// Source: the Config managed-rule list (the `SourceIdentifier` values
/// `Source$SourceIdentifier` refers to), which is also where each rule's own
/// description comes from; the per-entry functions below quote it. A managed rule NOT
/// listed here is left unevaluated — Config records no verdict for it rather than a
/// made-up one — which is why this table is the single statement of what this emulator
/// can judge.
pub const MANAGED_RULES: [ManagedRule; 7] = [
    ManagedRule {
        identifier: "S3_BUCKET_VERSIONING_ENABLED",
        resource_type: Some(S3_BUCKET_RESOURCE_TYPE),
        verdict: bucket_versioning_verdict,
    },
    ManagedRule {
        identifier: "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
        resource_type: Some(S3_BUCKET_RESOURCE_TYPE),
        verdict: bucket_encryption_verdict,
    },
    ManagedRule {
        identifier: "S3_BUCKET_LOGGING_ENABLED",
        resource_type: Some(S3_BUCKET_RESOURCE_TYPE),
        verdict: bucket_logging_verdict,
    },
    ManagedRule {
        identifier: "S3_BUCKET_REPLICATION_ENABLED",
        resource_type: Some(S3_BUCKET_RESOURCE_TYPE),
        verdict: bucket_replication_verdict,
    },
    ManagedRule {
        identifier: "ACM_CERTIFICATE_RSA_CHECK",
        resource_type: Some(super::observed_acm::ACM_CERTIFICATE_RESOURCE_TYPE),
        verdict: certificate_rsa_key_verdict,
    },
    ManagedRule {
        identifier: "API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED",
        resource_type: Some(super::observed_apigatewayv2::APIGATEWAYV2_STAGE_RESOURCE_TYPE),
        verdict: stage_default_route_detailed_metrics_verdict,
    },
    ManagedRule {
        identifier: "REQUIRED_TAGS",
        // "Checks if your resources have the tags that you specify": the check is about
        // the resource's TAGS rather than about one kind of resource, so which resources
        // it judges is what the rule's own scope says.
        resource_type: None,
        verdict: required_tags_verdict,
    },
];

/// The managed rule `source` names, when this emulator evaluates it.
///
/// Which managed rule a source names at all is [`managed_rule_identifier`]'s, so a
/// Custom Lambda or Custom Policy rule — which carries the caller's own implementation,
/// and which this emulator does not run — names none.
pub fn managed_rule_of(source: &Source) -> Option<&'static ManagedRule> {
    let identifier = managed_rule_identifier(source)?;
    MANAGED_RULES
        .iter()
        .find(|managed| managed.identifier == identifier)
}

/// The `ManagedRule` whose verdict reads a configuration item: its `configuration`
/// document and its `supplementaryConfiguration` blocks, each parsed.
///
/// Config "returns [`supplementaryConfiguration`] for certain resource types to
/// supplement the information returned for the `configuration` field"
/// (`ConfigurationItem$supplementaryConfiguration`), and for an S3 bucket it is where
/// the per-feature configuration a rule checks lives — so a verdict reads the item as
/// a whole rather than one member of it.
pub struct RecordedConfiguration {
    /// The item's `Configuration` document.
    pub configuration: ::serde_json::Value,
    /// The item's `supplementaryConfiguration` blocks, keyed as Config keys them.
    pub supplementary: BTreeMap<String, ::serde_json::Value>,
}

impl RecordedConfiguration {
    /// The supplementary block `name`, or `Null` when the item carries none.
    fn block(&self, name: &str) -> &::serde_json::Value {
        self.supplementary.get(name).unwrap_or(&::serde_json::Value::Null)
    }
}

/// The `supplementaryConfiguration` block Config records an S3 bucket's versioning
/// configuration under, and the member of it that carries the status — the
/// `GetBucketVersioning` answer, recorded as the configuration item carries it.
const BUCKET_VERSIONING_BLOCK: &str = "BucketVersioningConfiguration";
/// The block Config records an S3 bucket's default encryption configuration under — the
/// `GetBucketEncryption` answer.
const BUCKET_ENCRYPTION_BLOCK: &str = "ServerSideEncryptionConfiguration";
/// The block Config records an S3 bucket's server access logging configuration under — the
/// `GetBucketLogging` answer — and the member of it that names the bucket the logs are
/// delivered to (`LoggingEnabled$TargetBucket`: "specifies the bucket where you want Amazon
/// S3 to store server access logs").
const BUCKET_LOGGING_BLOCK: &str = "BucketLoggingConfiguration";
/// See [`BUCKET_LOGGING_BLOCK`].
const BUCKET_LOGGING_DESTINATION: &str = "destinationBucketName";
/// The block Config records an S3 bucket's replication configuration under — the
/// `GetBucketReplication` answer — the member of it that carries the rules that
/// configuration states, and the member of one rule that says whether S3 applies it
/// (`ReplicationRule$Status`: "specifies whether the rule is enabled").
const BUCKET_REPLICATION_BLOCK: &str = "BucketReplicationConfiguration";
/// See [`BUCKET_REPLICATION_BLOCK`].
const BUCKET_REPLICATION_RULES: &str = "rules";
/// See [`BUCKET_REPLICATION_BLOCK`].
const BUCKET_REPLICATION_RULE_STATUS: &str = "status";

/// The `ReplicationRuleStatus` a replication rule S3 applies carries
/// (`com.amazonaws.s3#ReplicationRuleStatus`, whose values are `Enabled` and `Disabled`).
const REPLICATION_RULE_STATUS_ENABLED: &str = "Enabled";

/// The Region whose endpoint a bucket LISTING is read through to learn the bucket's creation
/// date ([`observed_s3_buckets`]).
///
/// `ListBuckets` reports a bucket's `CreationDate` through this Region's endpoint — the one a
/// request that names no Region reaches — while every other Region's endpoint reports the
/// instant that Region's record of the bucket was last written, so a bucket configuration
/// written through a regional endpoint moves the date that endpoint reports. A configuration
/// item records the bucket's creation date, which is one instant whatever is written to the
/// bucket afterwards, so the listing behind it is read where that date is reported.
const BUCKET_CREATION_DATE_ENDPOINT_REGION: &str = "us-east-1";

/// `S3_BUCKET_VERSIONING_ENABLED` — "Checks if versioning is enabled for your S3
/// buckets": COMPLIANT exactly while the bucket's versioning configuration is
/// `Enabled`, which the recorder records in the [`BUCKET_VERSIONING_BLOCK`] block from
/// `GetBucketVersioning`. A bucket whose versioning has never been set carries no
/// status at all, and one whose versioning was suspended carries `Suspended`; neither
/// has versioning enabled.
fn bucket_versioning_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(
        subject.recorded.block(BUCKET_VERSIONING_BLOCK)["status"].as_str()
            == Some(VERSIONING_STATUS_ENABLED),
    )
}

/// `S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED` — "Checks whether the S3 buckets have
/// default encryption enabled": COMPLIANT exactly while a default server-side
/// encryption algorithm is in force for the bucket, which the recorder records in the
/// [`BUCKET_ENCRYPTION_BLOCK`] block from `GetBucketEncryption`.
fn bucket_encryption_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(
        subject.recorded.block(BUCKET_ENCRYPTION_BLOCK)["rules"]
            .as_array()
            .is_some_and(|rules| {
                rules.iter().any(|rule| {
                    rule["applyServerSideEncryptionByDefault"]["sseAlgorithm"]
                        .as_str()
                        .is_some_and(|algorithm| !algorithm.is_empty())
                })
            }),
    )
}

/// `S3_BUCKET_LOGGING_ENABLED` — "Checks whether logging is enabled for your S3 buckets.
/// The rule is NON_COMPLIANT if logging is not enabled": COMPLIANT exactly while server
/// access logging is in force for the bucket, which the recorder records in the
/// [`BUCKET_LOGGING_BLOCK`] block from `GetBucketLogging` — a bucket logging is not enabled
/// on carries no destination bucket there at all
/// (`GetBucketLoggingOutput$LoggingEnabled` is absent for such a bucket).
fn bucket_logging_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(
        subject.recorded.block(BUCKET_LOGGING_BLOCK)[BUCKET_LOGGING_DESTINATION]
            .as_str()
            .is_some_and(|destination| !destination.is_empty()),
    )
}

/// `S3_BUCKET_REPLICATION_ENABLED` — "Checks if your Amazon S3 buckets have replication
/// rules enabled. The rule is NON_COMPLIANT if an S3 bucket does not have replication rules
/// enabled": COMPLIANT exactly while the bucket's replication configuration states at least
/// one rule S3 APPLIES, which the recorder records in the [`BUCKET_REPLICATION_BLOCK`]
/// block from `GetBucketReplication`.
///
/// A bucket carrying no replication configuration has no rule to apply, and one whose every
/// rule is `Disabled` has none in force ([`REPLICATION_RULE_STATUS_ENABLED`] is the status
/// of a rule that is), so neither has replication enabled.
fn bucket_replication_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(
        subject.recorded.block(BUCKET_REPLICATION_BLOCK)[BUCKET_REPLICATION_RULES]
            .as_array()
            .is_some_and(|rules| {
                rules.iter().any(|rule| {
                    rule[BUCKET_REPLICATION_RULE_STATUS].as_str()
                        == Some(REPLICATION_RULE_STATUS_ENABLED)
                })
            }),
    )
}

/// How many bits long the key pair of an RSA certificate has to be for
/// `ACM_CERTIFICATE_RSA_CHECK` to find it compliant: "checks if RSA certificates managed by
/// AWS Certificate Manager (ACM) have a key length of at least '2048' bits", that rule's
/// own entry in *List of Config Managed Rules*.
const CERTIFICATE_MIN_RSA_KEY_BITS: u32 = 2048;

/// `ACM_CERTIFICATE_RSA_CHECK` — "checks if RSA certificates managed by AWS Certificate
/// Manager (ACM) have a key length of at least '2048' bits. The rule is NON_COMPLIANT if
/// the minimum key length is less than 2048 bits": COMPLIANT exactly while the RSA key pair
/// the certificate was issued over is at least [`CERTIFICATE_MIN_RSA_KEY_BITS`] bits, read
/// off the algorithm the recorder recorded for it
/// ([`super::observed_acm::CERTIFICATE_KEY_ALGORITHM`]).
///
/// A certificate whose key pair is NOT an RSA one is no subject of this check — its
/// parameter is a curve rather than a key length — so the rule places it at
/// `NOT_APPLICABLE` rather than at a verdict about a length it has none of; so is a
/// certificate whose item carries no key algorithm at all, which is nothing to judge.
fn certificate_rsa_key_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    let recorded = subject.recorded.configuration[super::observed_acm::CERTIFICATE_KEY_ALGORITHM]
        .as_str()
        .and_then(super::observed_acm::rsa_key_bits);
    match recorded {
        Some(bits) => verdict(bits >= CERTIFICATE_MIN_RSA_KEY_BITS),
        None => COMPLIANCE_TYPE_NOT_APPLICABLE,
    }
}

/// `API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED` — checks whether an API Gateway
/// v2 stage has detailed metrics enabled in its DEFAULT route settings: COMPLIANT exactly
/// while the stage's `defaultRouteSettings.detailedMetricsEnabled` is `true`, read off what
/// the recorder recorded for the stage
/// ([`super::observed_apigatewayv2::STAGE_DEFAULT_ROUTE_SETTINGS`],
/// [`super::observed_apigatewayv2::ROUTE_DETAILED_METRICS_ENABLED`]).
///
/// A stage whose default route settings carry no such preference — one created without any,
/// and one with no default route settings at all — does not have detailed metrics enabled,
/// so it is NON_COMPLIANT rather than left unjudged: the rule is non-compliant wherever
/// `detailedMetricsEnabled` is not set to `true` in those settings, and an unset route
/// setting is the setting being off.
fn stage_default_route_detailed_metrics_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict(
        subject.recorded.configuration[super::observed_apigatewayv2::STAGE_DEFAULT_ROUTE_SETTINGS]
            [super::observed_apigatewayv2::ROUTE_DETAILED_METRICS_ENABLED]
            == ::serde_json::Value::Bool(true),
    )
}

/// How many tag requirements one `REQUIRED_TAGS` rule states: "you can check up to 6 tags
/// at a time", which the rule takes as the numbered parameter pairs
/// [`required_tag_key_parameter`] names.
pub(super) const REQUIRED_TAG_PAIRS: usize = 6;

/// The parameter a `REQUIRED_TAGS` rule names its `pair`th required tag KEY in, as the
/// managed rule's own documentation spells it (`tag1Key` … `tag6Key`).
pub(super) fn required_tag_key_parameter(pair: usize) -> String {
    format!("tag{pair}Key")
}

/// The parameter a `REQUIRED_TAGS` rule names the values that `pair`th tag may carry in
/// (`tag1Value` … `tag6Value`), which is optional: a pair naming only a key requires the
/// tag whatever its value.
pub(super) fn required_tag_value_parameter(pair: usize) -> String {
    format!("tag{pair}Value")
}

/// `REQUIRED_TAGS` — "Checks if your resources have the tags that you specify": COMPLIANT
/// exactly while the resource carries every tag key the rule names and, for a key whose
/// pair also names values, carries one of those values under it.
///
/// The rule states its requirements as up to [`REQUIRED_TAG_PAIRS`] numbered parameter
/// pairs, and "separate multiple values with commas" is how a pair names more than one
/// acceptable value. A pair the rule leaves out — or one naming an empty key — requires
/// nothing, so a rule stating no requirement at all finds every resource compliant; the
/// tags the check reads are the ones the configuration item was RECORDED with, never ones
/// a request supplied.
fn required_tags_verdict(subject: &RecordedSubject<'_>) -> &'static str {
    verdict((1..=REQUIRED_TAG_PAIRS).all(|pair| {
        let Some(key) = subject.parameters.text(&required_tag_key_parameter(pair)) else {
            return true;
        };
        let key = key.trim();
        if key.is_empty() {
            return true;
        }
        let Some(held) = subject.tags.get(key) else {
            return false;
        };
        let accepted = subject
            .parameters
            .text(&required_tag_value_parameter(pair))
            .unwrap_or_default();
        accepted.trim().is_empty()
            || accepted
                .split(',')
                .any(|accepted| accepted.trim() == held.trim())
    }))
}

/// The `ComplianceType` a managed rule's check places a resource at: a check the
/// resource satisfies is `COMPLIANT`, one it does not is `NON_COMPLIANT`.
///
/// Visible to the whole state module because the rules whose subject is the ACCOUNT
/// (`super::account_rule`) place it the same way: one statement of what a satisfied check
/// amounts to.
pub(super) fn verdict(satisfied: bool) -> &'static str {
    if satisfied {
        COMPLIANCE_TYPE_COMPLIANT
    } else {
        COMPLIANCE_TYPE_NON_COMPLIANT
    }
}

/// One verdict change a pass produced: the rule whose verdict moved, the result that
/// now holds and the one it replaced (absent when this is the rule's first verdict for
/// the resource).
#[derive(Debug, Clone)]
pub struct ComplianceChange {
    /// The rule whose verdict changed.
    pub rule_name: String,
    /// That rule's ARN, which the notification carries.
    pub rule_arn: String,
    /// The verdict that now holds.
    pub new_result: EvaluationResultEntry,
    /// The verdict it replaced, where there was one.
    pub old_result: Option<EvaluationResultEntry>,
}

/// What the evaluation step needs about one recorded resource, copied out of the
/// inventory so the rules can be walked mutably while it is read.
struct RecordedResource {
    resource_type: String,
    resource_id: String,
    /// The configuration item a rule's check reads.
    recorded: RecordedConfiguration,
    /// When the configuration item was captured, which is the instant the evaluation a
    /// rule runs over it is ABOUT (`EvaluationResultIdentifier$OrderingTimestamp`: "the
    /// time of the event that triggered the evaluation").
    captured_at: SystemTime,
    /// The tags recorded with the configuration item, which a rule's scope can narrow
    /// by.
    tags: BTreeMap<String, String>,
}

impl RecordedResource {
    /// This resource as a managed rule's check reads it, under the requirements `parameters`
    /// states.
    fn subject<'a>(&'a self, parameters: &'a RuleParameters) -> RecordedSubject<'a> {
        RecordedSubject {
            recorded: &self.recorded,
            tags: &self.tags,
            parameters,
        }
    }
}

/// Whether a rule with `scope` covers the RECORDED resource `resource`: the rules
/// that can place THIS resource at a verdict.
fn scope_covers_recorded(scope: Option<&Scope>, resource: &RecordedResource) -> bool {
    scope_covers(
        scope,
        &resource.resource_type,
        &resource.resource_id,
        &resource.tags,
    )
}

/// Whether a rule with `scope` covers the recorded resource of type `resource_type` with
/// id `resource_id`, whose configuration item was recorded with `tags`.
///
/// A rule with no scope covers every recorded resource; a scope narrows by resource
/// type, by resource id and by the TAGS the configuration item was recorded with
/// (`Scope$TagKey`: "The tag key that is applied to only those Amazon Web Services
/// resources that you want to trigger an evaluation for the rule", with `TagValue`
/// narrowing further and only "if you also specify a tag key"). `ServicePrincipals`
/// narrows nothing: it is "populated only if the service-linked rule is created by a
/// service" and names the services the rule is FOR, not the resources it evaluates.
///
/// Visible to the whole state module because WHICH resources a rule covers is one
/// question: the evaluation Config performs itself asks it, and so does the invocation of
/// a change-triggered rule's own evaluator (`super::custom_lambda_rule`).
pub(super) fn scope_covers(
    scope: Option<&Scope>,
    resource_type: &str,
    resource_id: &str,
    tags: &BTreeMap<String, String>,
) -> bool {
    let Some(scope) = scope else {
        return true;
    };
    let covers_type = scope
        .compliance_resource_types
        .as_deref()
        .filter(|types| !types.is_empty())
        .is_none_or(|types| types.iter().any(|scoped| scoped == resource_type));
    let covers_id = scope
        .compliance_resource_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .is_none_or(|id| id == resource_id);
    let covers_tag = scope
        .tag_key
        .as_deref()
        .filter(|key| !key.is_empty())
        .is_none_or(|key| {
            tags.get(key).is_some_and(|held| {
                scope
                    .tag_value
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .is_none_or(|value| value == held)
            })
        });
    covers_type && covers_id && covers_tag
}

impl ComAmazonawsConfigserviceStarlingdoveserviceState {
    /// Note the recording-and-evaluation pass this account owes next, due
    /// [`RECORDING_PASS_DUE_AFTER`] from `now`.
    ///
    /// A pass is owed while a recorder is RECORDING — Config observes nothing while every
    /// recorder is stopped — and while any rule is still owed the evaluation pass a write
    /// or an on-demand call invoked, because "when you create a rule, Config evaluates
    /// your resources against the rule automatically" (`PutConfigRule`) whether or not a
    /// recorder is running. An account that owes neither owes no pass, which is also what
    /// ends the pump.
    ///
    /// A pass ALREADY owed keeps the instant it falls due at: it is the pass the account
    /// owes, and pushing it out on every call that notes one would let a caller that keeps
    /// calling hold recording off for as long as it kept calling.
    pub fn owe_recording_pass(&mut self, now: SystemTime) {
        let owed = self.recording_recorder().is_some() || self.owes_rule_evaluation();
        if !owed {
            self.recording_pass_due = None;
            return;
        }
        if self.recording_pass_due.is_none() {
            self.recording_pass_due = Some(now + RECORDING_PASS_DUE_AFTER);
        }
    }

    /// Whether any rule of this account is still owed an evaluation pass — one a write or
    /// an on-demand call invoked that no pass has PERFORMED yet
    /// ([`super::RuleEvaluationEntry::pass_owed`]) — or still owes the invocation of the
    /// evaluator that delivers its verdicts ([`super::custom_lambda_rule`]).
    ///
    /// Owed until a pass has evaluated the rule, not merely while the pass is still in
    /// flight: a pass evaluates a rule once the span it completes after has elapsed
    /// ([`super::RuleEvaluationEntry::in_progress`]), so a pass that ran before that
    /// instant leaves the rule owing one and the clock passing the instant evaluates
    /// nothing. A rule this emulator has no implementation for records nothing when a pass
    /// reaches it, and owes none after that — that is what ends the pump: an account whose
    /// recorders are stopped and whose rules have all had their pass owes no further work.
    fn owes_rule_evaluation(&self) -> bool {
        self.config_rules.values().any(|rule| {
            rule.state == CONFIG_RULE_STATE_ACTIVE
                && (rule.evaluation.pass_owed || rule.owes_evaluator_invocation())
        })
    }

    /// Give up the lease the pump `id` holds on this store's passes.
    ///
    /// The lease is TAKEN through [`super::PumpClaim`], which gives it up again however
    /// the pump that holds it ends — so this is the one way it is released, and there is
    /// no second way to take it that would skip that guard.
    pub fn release_recording_pump(&mut self, id: u64) {
        self.recording_pump.release(id);
    }

    /// The instant this store's next pass falls due, for the pump `id`: the lease is
    /// renewed in the same critical section, and given up when the account owes no
    /// further pass — so no pass can be owed while no pump is running.
    ///
    /// A pump ends when the account OWES nothing — which is what stopping every recorder
    /// does — and not merely because the pass it was going to run has already been taken:
    /// a recorder that is recording goes on owing the next pass, so the instant it falls
    /// due at is noted again here ([`Self::owe_recording_pass`]).
    ///
    /// `None` ends that pump's loop, which is also what it answers when another pump has
    /// taken the lease over.
    pub fn next_recording_pass_due_or_release_pump(
        &mut self,
        id: u64,
        now: SystemTime,
    ) -> Option<SystemTime> {
        if self.recording_pass_due.is_none() {
            self.owe_recording_pass(now);
        }
        let Some(due) = self.recording_pass_due else {
            self.release_recording_pump(id);
            return None;
        };
        self.recording_pump.renew(id, now).then_some(due)
    }

    /// The pass the clock has made due as of `now`, as the resource types the recording
    /// recorder records and this emulator can observe; `None` when no pass is due yet.
    ///
    /// The due instant is NOT cleared here: what clears it is a pass that was PERFORMED
    /// ([`Self::note_recording_pass_performed`]), which owes the next one from the instant
    /// the recorded state was brought up to date. That is what makes continuous recording
    /// survive a pass nothing finished — a task the host stopped driving, one that was
    /// given up on, one dropped with the request it was started from — because the pass is
    /// still owed afterwards and whatever reaches it next performs it, rather than the
    /// account going on reporting `recording: true` while nothing is ever recorded again.
    /// Two callers reaching one owed pass together each perform it, which records the same
    /// state twice and writes a configuration item once: an observation of a resource that
    /// is still in the state its held item records writes nothing
    /// ([`Self::record_discovered_resource`]).
    /// ONE of them is observed per pass, taken in TURN: a pass does a BOUNDED piece of the
    /// recording this account owes, the way it records a bounded number of verdict changes
    /// ([`MAX_CHANGES_PER_PASS`]), and the next pass continues with the next type. What one
    /// pass has to finish inside its budget ([`PASS_ANSWERS_WITHIN`]) is then one type's
    /// resources rather than every resource of every type the recorder records — so an
    /// account whose whole observation is slower than that budget still records each of its
    /// types, instead of every pass being given up on before any of them is written. The
    /// types come round again a pass apart ([`RECORDING_PASS_DUE_AFTER`]), and the turn
    /// MOVES ON here, under the guard that took the pass, so a pass nothing finished does
    /// not leave the same type taken for ever.
    /// The ONE pass that observes every recorded type at once is the INVENTORY a recorder
    /// that has just begun recording owes ([`Self::owe_recording_inventory`]): the account as
    /// one picture, taken by the recorder's own clock rather than by the call that started it.
    pub fn take_due_recording_pass(&mut self, now: SystemTime) -> Option<Vec<&'static str>> {
        if self.recording_pass_due.is_none_or(|due| now < due) {
            return None;
        }
        let recorded = self.recorded_resource_types();
        if recorded.is_empty() {
            // Nothing is observed while the recorder this account holds is not recording;
            // the pass is still the one that evaluates the rules the account owes a
            // verdict for.
            return Some(Vec::new());
        }
        if self.recording_inventory_owed {
            // The INVENTORY a recorder that has just begun recording owes
            // ([`Self::recording_inventory_owed`]): every recorded type at once, so what the
            // account holds is recorded as ONE picture — which is what a snapshot of the
            // recorded state is a complete picture of — rather than one type per pass. Taken
            // under the guard that took the pass, so it is owed once however that pass ends,
            // and a type a pass given up on part-way did not reach comes round by turn.
            self.recording_inventory_owed = false;
            return Some(recorded);
        }
        let turn = self.recording_pass_turn % recorded.len();
        self.recording_pass_turn = self.recording_pass_turn.wrapping_add(1);
        Some(vec![recorded[turn]])
    }

    /// Note that this account owes the INVENTORY a configuration recorder takes when it
    /// begins recording, which the next pass performs
    /// ([`Self::recording_inventory_owed`]).
    ///
    /// Called in the critical section that turns recording on, for the recorder that had
    /// not recorded before: a recorder RESUMING records nothing of the state the stopped
    /// window left behind, so it owes no inventory of it (`super::resumed_recording`).
    pub fn owe_recording_inventory(&mut self) {
        self.recording_inventory_owed = true;
    }

    /// The resource types one pass OBSERVES: the ones this emulator can read and the
    /// account records ([`Self::records_resource_type`]).
    ///
    /// The list is EMPTY while a recorder the account HOLDS is not recording: nothing is
    /// observed then, and the pass is still the one that evaluates the rules the account
    /// owes a verdict for.
    ///
    /// A GLOBAL resource type is observed only where the recording group asks for the
    /// global resource types (`RecordingGroup$includeGlobalResourceTypes`) or names that
    /// type itself, which is what a group of `allSupported` alone does not cover
    /// (`PutConfigurationRecorder`: "Default is to record all supported resource types,
    /// excluding the global IAM resource types").
    pub fn recorded_resource_types(&self) -> Vec<&'static str> {
        OBSERVABLE_RESOURCE_TYPES
            .into_iter()
            .filter(|resource_type| self.records_resource_type(resource_type))
            .collect()
    }

    /// Note that a pass has brought the recorded state up to date as of `now`: the next
    /// pass this account owes falls due [`RECORDING_PASS_DUE_AFTER`] from here.
    ///
    /// Called under the same guard that recorded what the pass observed, so the instant
    /// the next pass is owed from is the instant the inventory reflects — and an account
    /// that owes no further pass (every recorder stopped, every rule evaluated) owes none.
    pub fn note_recording_pass_performed(&mut self, now: SystemTime) {
        self.recording_pass_due = None;
        self.owe_recording_pass(now);
    }

    /// Note that the recorders that are RECORDING have processed a recording event as of
    /// `now`, which is what the status `DescribeConfigurationRecorderStatus` reports is
    /// about: `lastStatus` is "the status of the latest recording event processed by the
    /// recorder", so an account whose pass has observed its resources reports that event
    /// at `RECORDER_STATUS_SUCCESS` — stamped at the instant the pass processed it
    /// ([`super::RecorderStatusEntry::note_event_processed`]).
    ///
    /// The PASS processes an event for every type it OBSERVED, whether or not the account
    /// had changed; an observation a request performs for its own answer
    /// ([`materialise_recorded_types`], [`materialise_recorded_resources`]) processes one
    /// when it WROTE a configuration item ([`Self::record_observed`]), because such an item
    /// is recording the recorder performed. An observation that found nothing to record is
    /// no event of its own, which is what keeps the transient `Pending` status a caller
    /// describing the recorder straight after starting it observes.
    ///
    /// A recorder that is NOT recording processes no event, so its status stays where it
    /// was: what Config observed is not an event of a recorder that was off.
    pub fn note_recording_event_processed(&mut self, now: SystemTime) {
        for status in self.recorder_status.values_mut() {
            if status.recording {
                status.note_event_processed(now);
            }
        }
    }

    /// Whether this account holds NO configuration recorder at all.
    ///
    /// Such an account has said nothing about what Config records for it, and the
    /// resources it holds are still there to be found: what Config has of it is its own
    /// discovery of it, over every supported type this emulator can observe
    /// ([`OBSERVABLE_RESOURCE_TYPES`]). That is what a read of the inventory reports from
    /// — "resources that Config has discovered, including those that Config is not
    /// currently recording" (`ListDiscoveredResources`) — so the inventory is not a
    /// projection of some recording group, and an account that configured no recorder is
    /// not an account Config knows nothing about.
    ///
    /// A recorder the account DOES hold has said what it wants recorded, and from then on
    /// it is what decides: a stopped one records nothing, and a recording group that
    /// leaves a type out leaves it out. So this is about the account that holds no
    /// recorder at all, never about one whose recorder is off.
    ///
    /// No recorder's clock owes a pass for such an account
    /// ([`Self::owe_recording_pass`]), so what performs its discovery is the observation a
    /// REPORT of those resources makes before it answers ([`materialise_recorded_types`],
    /// [`materialise_recorded_resources`]): the inventory a read reports is the one the
    /// account held at the instant it was asked.
    ///
    /// Asked HERE by every read that projects the inventory, so none of them can disagree
    /// with another about such an account.
    pub fn holds_no_configuration_recorder(&self) -> bool {
        self.recorders.is_empty()
    }

    /// Whether this account is RECORDING `resource_type` at this instant: what the
    /// configuration recorder the account HOLDS says about it, and — for an account that
    /// holds none — Config's own discovery of the resources this emulator can observe.
    ///
    /// The ONE statement of what the account records, so the pass that OBSERVES the
    /// resources of a type ([`Self::take_due_recording_pass`]) and the write that RECORDS
    /// what it observed ([`Self::record_observed`]) cannot disagree about it.
    ///
    /// A GLOBAL resource type is recorded only where the recording group asks for the
    /// global resource types (`RecordingGroup$includeGlobalResourceTypes`) or names that
    /// type itself, which is what a group of `allSupported` alone does not cover
    /// (`PutConfigurationRecorder`: "Default is to record all supported resource types,
    /// excluding the global IAM resource types") — and that holds of the discovery an
    /// account with no recorder has just the same, because the exclusion is of the global
    /// types themselves and not of one recorder's group.
    pub fn records_resource_type(&self, resource_type: &str) -> bool {
        let Some(recorder) = self.recording_recorder() else {
            return self.holds_no_configuration_recorder()
                && !super::observed_iam::is_global_resource_type(resource_type);
        };
        match recorder.recording_group.as_ref() {
            // A recorder stored without a recording group records every supported
            // resource type, as a group of `allSupported` does.
            None => !super::observed_iam::is_global_resource_type(resource_type),
            Some(group) => {
                super::group_records_resource_type(group, resource_type)
                    && super::observed_iam::group_records_global_resource_type(
                        group,
                        resource_type,
                    )
            }
        }
    }

    /// What ONE observation of `resource_type` re-reads: the plan the observation of that
    /// type is performed under ([`ObservationPlan`]).
    ///
    /// The resources the inventory already holds an item for take TURNS: this answers the
    /// turn's worth of them — at most `refreshed`, starting after the id the last
    /// observation of this type read last and wrapping round the type's own ordering — and
    /// notes where the next observation resumes, so every recorded resource is re-read
    /// within a bounded number of observations however many of them the account holds. An
    /// account holding no more resources of the type than `refreshed` is read in full by
    /// every observation, because the window then wraps round the whole of it.
    ///
    /// The turn is noted HERE, as the plan is handed out, rather than after the observation
    /// it is handed to has been recorded: an observation cut short by its own bound has then
    /// spent that turn, and the resources it did not reach wait for the window to come round
    /// again. That is what keeps this a single decision taken under one guard — the
    /// observation itself runs with the guard released — and the wrap is what makes it cost
    /// a turn rather than a resource's recording.
    pub fn plan_observation(&mut self, resource_type: &str, refreshed: usize) -> ObservationPlan {
        let held: BTreeSet<String> = self
            .discovered_resources
            .keys()
            .filter(|(held_type, _)| held_type == resource_type)
            .map(|(_, resource_id)| resource_id.clone())
            .collect();
        let resumes_after = self.observation_resumes_after.get(resource_type).cloned();
        let mut window: Vec<String> = match resumes_after {
            Some(last) => held
                .range((::std::ops::Bound::Excluded(last), ::std::ops::Bound::Unbounded))
                .take(refreshed)
                .cloned()
                .collect(),
            None => held.iter().take(refreshed).cloned().collect(),
        };
        // The window WRAPS: a turn that reached the end of the type's ordering goes on from
        // its start, so the resources before the resume point are not left for ever.
        if window.len() < refreshed {
            window.extend(held.iter().take(refreshed - window.len()).cloned());
        }
        match window.last() {
            Some(last) => {
                self.observation_resumes_after
                    .insert(resource_type.to_string(), last.clone());
            }
            None => {
                self.observation_resumes_after.remove(resource_type);
            }
        }
        let refresh: BTreeSet<String> = window.into_iter().collect();
        // The resources the inventory holds no item for take turns as well
        // ([`NEW_RESOURCES_READ_PER_OBSERVATION`]); which ones they are is known only once
        // the type has been listed, so this observation's turn is a budget it spends as it
        // walks that listing.
        ObservationPlan::reading(held, refresh, NEW_RESOURCES_READ_PER_OBSERVATION)
    }

    /// Record what a pass OBSERVED for one resource type: a configuration item per
    /// resource the owning service reported, and the DELETION of a resource of that
    /// type the inventory holds and the pass did not see.
    ///
    /// A resource the pass SPOKE ABOUT and could not read is neither
    /// ([`ObservedResources::unread`]): nothing the pass read says what state that resource
    /// is in, or whether it is still there, so no item is recorded for it and no deletion
    /// either — while every resource the pass DID read is recorded.
    ///
    /// Every item goes in through [`Self::record_discovered_resource`], so a resource
    /// keeps the instant Config FIRST recorded it and the states it has already left,
    /// and a deleted resource keeps its entry carrying the instant it went away — a
    /// discovered-resource read can be asked to include deleted resources.
    ///
    /// Answers the configuration items the pass RECORDED, which are the ones the delivery
    /// channel owes a change notification for; an observation of a resource that is still
    /// in the state its held item records contributes none.
    ///
    /// Nothing is recorded for a type the account is no longer RECORDING
    /// ([`Self::records_resource_type`]). A pass reads the resources from their own
    /// services with this store's guard RELEASED, so the recorder can be stopped — or its
    /// recording group narrowed — while it is reading: Config records nothing while it is
    /// not recording, so what such a pass read is dropped rather than written as though
    /// the recorder had still been on. The decision is taken here, under the guard that
    /// writes, which is the only instant at which it holds.
    pub fn record_observed(
        &mut self,
        resource_type: &str,
        observed: ObservedResources,
        now: SystemTime,
    ) -> Vec<RecordedItemChange> {
        self.record_observed_within(resource_type, None, observed, now)
    }

    /// Record what an observation NARROWED to `resource_ids` found for one resource type,
    /// for a request about those NAMED resources ([`materialise_recorded_resources`]).
    ///
    /// The same write as [`Self::record_observed`]; the one difference is the SCOPE the
    /// deletion sweep spans, because only a resource the observation spoke about can be
    /// reported gone by it — nothing it read says anything about the resources it did not
    /// ask the owning service about.
    pub fn record_observed_keys(
        &mut self,
        resource_type: &str,
        resource_ids: &BTreeSet<String>,
        observed: ObservedResources,
        now: SystemTime,
    ) -> Vec<RecordedItemChange> {
        self.record_observed_within(resource_type, Some(resource_ids), observed, now)
    }

    /// The ONE write behind both readings of an observation, so the two cannot drift:
    /// `only` is the ids the observation was narrowed to, or `None` for an observation of
    /// every resource of the type.
    ///
    /// What `only` decides is WHICH resources this write speaks about: the items it records
    /// are those resources', and the resources it can report GONE — ones the inventory holds
    /// that the observation did not see — are those it spoke about and no others.
    fn record_observed_within(
        &mut self,
        resource_type: &str,
        only: Option<&BTreeSet<String>>,
        observed: ObservedResources,
        now: SystemTime,
    ) -> Vec<RecordedItemChange> {
        if !self.records_resource_type(resource_type) {
            return Vec::new();
        }
        let ObservedResources { read, unread } = observed;
        let mut recorded = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for entry in read {
            if entry.resource_type != resource_type
                || only.is_some_and(|wanted| !wanted.contains(&entry.resource_id))
            {
                continue;
            }
            seen.insert(entry.resource_id.clone());
            recorded.extend(self.record_discovered_resource(entry));
        }
        // What the observation spoke about and did not see is GONE: its item is the state
        // the resource was last recorded in, carrying the instant it went away.
        let spoken_for: Vec<String> = match only {
            Some(wanted) => wanted.iter().cloned().collect(),
            None => self
                .discovered_resources
                .keys()
                .filter(|(held_type, _)| held_type == resource_type)
                .map(|(_, resource_id)| resource_id.clone())
                .collect(),
        };
        let gone: Vec<DiscoveredResourceEntry> = spoken_for
            .into_iter()
            // A resource the observation could not READ is not one it saw gone: nothing it
            // read says anything about that resource, so its held item stands
            // ([`ObservedResources::unread`]).
            .filter(|resource_id| !seen.contains(resource_id) && !unread.contains(resource_id))
            .filter_map(|resource_id| {
                let held = self
                    .discovered_resources
                    .get(&(resource_type.to_string(), resource_id))?;
                held.deleted_at.is_none().then(|| DiscoveredResourceEntry {
                    deleted_at: Some(now),
                    last_recorded_at: Some(now),
                    ..held.clone()
                })
            })
            .collect();
        for entry in gone {
            recorded.extend(self.record_discovered_resource(entry));
        }
        // A configuration item WRITTEN for a resource of a type the recorder records is a
        // recording event that recorder processed, which is what the status it reports is
        // about: `lastStatus` is "the status of the latest recording event processed by the
        // recorder" (`ConfigurationRecorderStatus$lastStatus`). It is noted HERE — the one
        // write behind every observation — so the status is backed by recording the recorder
        // performed whichever observation performed it, and a recorder whose items were all
        // recorded by the observation a REQUEST makes does not go on reporting its first
        // event as pending.
        if !recorded.is_empty() {
            self.note_recording_event_processed(now);
        }
        recorded
    }

    /// Evaluate the account's rules as of `now` — the managed rules over the recorded
    /// resources in their scope, and the account-wide managed rules over the account's own
    /// configuration `account` where the pass observed it — recording one result per rule
    /// and subject, and answer the verdicts that CHANGED.
    ///
    /// A rule is evaluated when it is `ACTIVE`, when the pass it is owed has fallen due
    /// ([`super::RuleEvaluationEntry::in_progress`]) and when this emulator has its
    /// implementation ([`MANAGED_RULES`], [`super::account_rule::ACCOUNT_MANAGED_RULES`]);
    /// anything else records nothing, so a rule whose logic is not here keeps reporting
    /// `INSUFFICIENT_DATA` rather than a synthesised verdict.
    ///
    /// A rule this pass did NOT evaluate — one whose pass has not fallen due yet, one
    /// whose part of the account's configuration could not be observed, and one left over
    /// past the pass's own budget — keeps owing its pass
    /// ([`super::RuleEvaluationEntry::pass_owed`]), so a further pass is owed and
    /// evaluates it. Everything else the pass REACHED has had its pass, the rules this
    /// emulator records nothing for included.
    pub fn evaluate_rules(
        &mut self,
        account: Option<&super::ObservedAccount>,
        now: SystemTime,
    ) -> Vec<ComplianceChange> {
        // The configuration items the recorder has captured, copied out so the rules
        // below can be walked mutably. A resource whose deletion is recorded is no
        // longer there to evaluate, and one no configuration item has been recorded for
        // has nothing to evaluate against.
        let recorded: Vec<RecordedResource> = self
            .discovered_resources
            .values()
            .filter(|entry| entry.deleted_at.is_none())
            .filter_map(|entry| {
                Some(RecordedResource {
                    resource_type: entry.resource_type.clone(),
                    resource_id: entry.resource_id.clone(),
                    recorded: RecordedConfiguration {
                        configuration: ::serde_json::from_str(entry.configuration.as_deref()?)
                            .ok()?,
                        supplementary: entry
                            .supplementary_configuration
                            .iter()
                            .filter_map(|(block, value)| {
                                Some((block.clone(), ::serde_json::from_str(value).ok()?))
                            })
                            .collect(),
                    },
                    captured_at: entry.last_recorded_at?,
                    tags: entry.tags.clone(),
                })
            })
            .collect();

        let mut changes: Vec<ComplianceChange> = Vec::new();
        for rule in self.config_rules.values_mut() {
            if rule.state != CONFIG_RULE_STATE_ACTIVE || rule.evaluation.in_progress(now) {
                continue;
            }
            let Some(managed) = managed_rule_of(&rule.source) else {
                // A rule whose subject is the ACCOUNT is placed from the account's own
                // configuration instead, which this pass has only where that
                // configuration could be read (`super::account_rule`). A rule left
                // unevaluated there keeps owing its pass.
                if super::account_managed_rule_of(&rule.source).is_some() {
                    if let Some(account) = account {
                        changes.extend(rule.evaluate_against_account(account, now));
                    }
                    continue;
                }
                // A rule this emulator has no implementation for records nothing, and the
                // pass that reached it is the pass it was owed.
                rule.evaluation.note_pass_performed();
                continue;
            };
            // The instant Config invoked the pass this rule is owed, which the result
            // reports as the rule's invocation time; a pass no write asked for is
            // invoked at the instant it runs.
            let invoked_at = rule.evaluation.invoked_at.unwrap_or(now);
            // The requirements this rule states, read once for every resource it judges.
            let parameters = RuleParameters::of(rule.input_parameters.as_deref());
            for resource in &recorded {
                // A rule whose check is about one kind of resource judges that kind alone;
                // one whose check is about any resource is narrowed by its scope only.
                if managed
                    .resource_type
                    .is_some_and(|wanted| wanted != resource.resource_type)
                    || !scope_covers_recorded(rule.scope.as_ref(), resource)
                {
                    continue;
                }
                if changes.len() >= MAX_CHANGES_PER_PASS {
                    // What is left stays UNevaluated, so the next pass evaluates it.
                    return changes;
                }
                let result = EvaluationResultEntry {
                    config_rule_invoked_time: invoked_at,
                    result_recorded_time: now,
                    ..EvaluationResultEntry::new(
                        &resource.resource_type,
                        &resource.resource_id,
                        EVALUATION_MODE_DETECTIVE,
                        (managed.verdict)(&resource.subject(&parameters)),
                        resource.captured_at,
                    )
                };
                // The rule's own writer records it, which is what keeps a rule's results
                // bounded and decides whether the verdict MOVED — the verdict it replaces
                // is what a notification reports the resource changed from.
                changes.extend(rule.record_verdict(result));
            }
            // The pass this rule was owed has now evaluated the resources in its scope.
            rule.evaluation.settle(now);
            rule.evaluation.note_pass_performed();
        }
        changes
    }
}

/// Run the recording-and-evaluation pass the clock has made due as of `now`, and
/// publish every compliance change it produced.
///
/// Takes the callback rather than an `OperationContext`, because the pump that calls it
/// outlives the request that started it; a handler reaches it through
/// [`drive_recorder_clock`]. No lock is held across an await: the pass takes the store's
/// guard to decide what is due, releases it to read the resources from their own
/// services, takes it again to record and evaluate, and releases it before publishing.
pub async fn run_due_recording_pass<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    now: SystemTime,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let Some(resource_types) = state.lock().take_due_recording_pass(now) else {
        return;
    };
    run_recording_pass(callback, engine, region, now, resource_types).await;
}

/// Perform ONE recording-and-evaluation pass over `resource_types` as of `now`: observe
/// the resources of each type through the service that owns it, record what changed,
/// re-evaluate the rules, and publish what that produced.
///
/// The caller has already decided that this pass is owed: the clock made it due
/// ([`run_due_recording_pass`]).
async fn run_recording_pass<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    now: SystemTime,
    resource_types: Vec<&'static str>,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // ONE type at a time, each one's observation recorded as soon as it is READ: a pass the
    // pump gives up on part-way through ([`PASS_ANSWERS_WITHIN`]) then keeps what it
    // observed before that rather than dropping all of it, so recording goes on making
    // progress in an account whose whole observation is slower than one pass's budget. The
    // guard is taken to write and released before the next type is read, so no lock is held
    // across an await.
    let mut recorded = Vec::new();
    for resource_type in resource_types {
        // What this pass re-reads of the resources already recorded, and what it leaves to
        // the passes after it ([`ObservationPlan`]): decided under the guard, because it is
        // read off the inventory and noted onto it.
        let plan = state
            .lock()
            .plan_observation(resource_type, RESOURCES_REFRESHED_PER_OBSERVATION);
        let observed =
            observed_resources(callback, region, now, vec![resource_type], None, &plan).await;
        let mut store = state.lock();
        for (observed_type, found) in observed {
            recorded.extend(store.record_observed(observed_type, found, now));
            // The recorders that are recording have now PROCESSED a recording event, which
            // is what their reported status is about: this pass observed the resources of a
            // type they record and recorded what it found. Noted per type, under the guard
            // that wrote it, so a pass given up on later still reports the event it did
            // process. A type the pass could not READ is not among these, so a pass that
            // observed nothing processes no event.
            store.note_recording_event_processed(now);
        }
    }
    // The ACCOUNT's own configuration, read only while this account holds a rule whose
    // subject is the account: a rule nothing asks about costs no read, and the part of that
    // configuration whose own service could not be read leaves the rules about it
    // unevaluated rather than placed at a verdict nothing computed.
    let account = if state.lock().evaluates_account_rules() {
        Some(super::account_rule::observed_account(callback, region).await)
    } else {
        None
    };

    let changes = {
        let mut store = state.lock();
        // A configuration item this pass RECORDED triggers the rules whose scope covers
        // the resource it is about, which is what owes their evaluators an invocation
        // (`super::custom_lambda_rule`).
        store.owe_change_triggered_invocations(&recorded, now);
        let changes = store.evaluate_rules(account.as_ref(), now);
        // The recorded state is now what the account held: the pass this one was owed has
        // been performed, and the next one falls due from here. Noted under the guard that
        // wrote it, so an account whose recording nothing else resumes cannot be left owing
        // a pass that was taken and never performed.
        store.note_recording_pass_performed(SystemTime::now());
        changes
    };

    // The evaluators Config has to INVOKE for the rules it does not evaluate itself: a
    // Custom Lambda rule is evaluated by the function the account points it at, which
    // delivers its verdict back with `PutEvaluations` (`super::custom_lambda_rule`). The
    // invocations happen with the store's guard released, because the function they run
    // calls back into this same emulator.
    super::invoke_due_rule_evaluators(callback, engine, region).await;

    // Each configuration item the pass recorded is streamed to the delivery channel's
    // Amazon SNS topic, which is what a consumer subscribed to that topic receives.
    stream_recorded_item_changes(callback, engine, region, &recorded, now).await;

    // What the account has standing instructions to remediate: the resources a verdict
    // just placed at NON_COMPLIANT under a rule whose remediation configuration is
    // AUTOMATIC. The executions are recorded under the same guard that decided them,
    // and the runs happen with the guard released, as a started execution's do.
    let actions = state.lock().automatic_remediations(&changes, now);

    for change in changes {
        let detail = compliance_change_detail(
            &change.rule_name,
            &change.rule_arn,
            region,
            &change.new_result,
            change.old_result.as_ref(),
            now,
        );
        publish_service_event_via(callback, region, COMPLIANCE_CHANGE_DETAIL_TYPE, &detail).await;
    }

    run_remediation_actions(callback, engine, region, &actions).await;

    // What the runs of the remediation executions already in flight have got to: each is
    // an automation execution another service runs, and only a call to that service can
    // learn it, so every pass reads back the ones that have not ended
    // (`super::remediation`).
    super::follow_remediation_automations(callback, engine, region).await;
}

/// What the resources of `resource_types` LOOK LIKE now, read through the service that
/// owns each type.
///
/// Only a type whose LISTING was actually read is answered for: a listing that failed says
/// nothing about what the account holds, and recording it as empty would record every
/// resource of that type as deleted. A type this emulator cannot observe is answered for
/// by nobody and so is not recorded at all. A type whose listing WAS read answers for every
/// resource of it that was read, and names the ones that were not
/// ([`ObservedResources`]), so one unreadable resource costs that resource's recording and
/// no other's.
/// `only` NARROWS the observation to the resources whose ids it carries: the listing of
/// each type is read as it always is — a listing read short says nothing about what the
/// account holds — and the per-resource reads behind it are made for the named resources
/// alone. What a request about one resource costs, and whether it finishes, is then the
/// same whatever else the account holds; `None` observes every resource of the type, which
/// is what a recording pass does.
///
/// `plan` is what bounds THAT observation in turn ([`ObservationPlan`]): the resources the
/// inventory already holds an item for take turns at being re-read, and the resources new to
/// it take turns at being read, so an observation of a whole type costs a bounded number of
/// reads rather than one read per resource the account holds. It decides nothing
/// for an observation narrowed by `only`, whose resources are what the request is about.
async fn observed_resources(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    resource_types: Vec<&'static str>,
    only: Option<&BTreeSet<String>>,
    plan: &ObservationPlan,
) -> Vec<(&'static str, ObservedResources)> {
    let mut observed: Vec<(&'static str, ObservedResources)> = Vec::new();
    for resource_type in resource_types {
        if resource_type == S3_BUCKET_RESOURCE_TYPE {
            if let Some(buckets) = observed_s3_buckets(callback, region, now, only, plan).await {
                observed.push((resource_type, buckets));
            }
        }
        if resource_type == SQS_QUEUE_RESOURCE_TYPE {
            if let Some(queues) = observed_sqs_queues(callback, region, now, only, plan).await {
                observed.push((resource_type, queues));
            }
        }
        if resource_type == super::observed_acm::ACM_CERTIFICATE_RESOURCE_TYPE {
            if let Some(certificates) =
                super::observed_acm::observed_acm_certificates(callback, region, now, only, plan)
                    .await
            {
                observed.push((resource_type, certificates));
            }
        }
        if resource_type == super::observed_apigatewayv2::APIGATEWAYV2_API_RESOURCE_TYPE {
            if let Some(apis) = super::observed_apigatewayv2::observed_apigatewayv2_apis(
                callback, region, now, only,
            )
            .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(apis)));
            }
        }
        if resource_type == super::observed_apigatewayv2::APIGATEWAYV2_STAGE_RESOURCE_TYPE {
            if let Some(stages) = super::observed_apigatewayv2::observed_apigatewayv2_stages(
                callback, region, now, only,
            )
            .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(stages)));
            }
        }
        if resource_type == super::observed_ec2::EC2_INSTANCE_RESOURCE_TYPE {
            if let Some(instances) =
                super::observed_ec2::observed_ec2_instances(callback, region, now, only).await
            {
                observed.push((resource_type, ObservedResources::read_in_full(instances)));
            }
        }
        if resource_type == super::observed_iam::IAM_ROLE_RESOURCE_TYPE {
            if let Some(roles) =
                super::observed_iam::observed_iam_roles(callback, region, now, only, plan).await
            {
                observed.push((resource_type, roles));
            }
        }
        if resource_type == super::observed_iam::IAM_POLICY_RESOURCE_TYPE {
            if let Some(policies) =
                super::observed_iam::observed_iam_policies(callback, region, now, only, plan).await
            {
                observed.push((resource_type, policies));
            }
        }
        if resource_type == super::observed_lambda::LAMBDA_FUNCTION_RESOURCE_TYPE {
            if let Some(functions) =
                super::observed_lambda::observed_lambda_functions(callback, region, now, only)
                    .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(functions)));
            }
        }
        if resource_type == super::observed_lightsail::LIGHTSAIL_STATIC_IP_RESOURCE_TYPE {
            if let Some(static_ips) =
                super::observed_lightsail::observed_lightsail_static_ips(
                    callback, region, now, only,
                )
                .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(static_ips)));
            }
        }
        if resource_type == super::observed_lightsail::LIGHTSAIL_BUCKET_RESOURCE_TYPE {
            if let Some(buckets) =
                super::observed_lightsail::observed_lightsail_buckets(callback, region, now, only)
                    .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(buckets)));
            }
        }
        if resource_type == super::observed_lightsail::LIGHTSAIL_DISK_RESOURCE_TYPE {
            if let Some(disks) =
                super::observed_lightsail::observed_lightsail_disks(callback, region, now, only)
                    .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(disks)));
            }
        }
        if resource_type == super::observed_lightsail::LIGHTSAIL_CERTIFICATE_RESOURCE_TYPE {
            if let Some(certificates) =
                super::observed_lightsail::observed_lightsail_certificates(
                    callback, region, now, only,
                )
                .await
            {
                observed.push((resource_type, ObservedResources::read_in_full(certificates)));
            }
        }
    }
    observed
}

/// Observe the resources of the types `resource_types` NAMES and record what changed — for
/// a request whose answer is read from those resources' configuration items.
///
/// What a recorder that is recording owes for a resource of a type it records is the
/// configuration item of the state that resource is in; a read ABOUT that type therefore
/// observes it before it answers, so the item it reports is the one the resource's
/// configuration owed at the instant it was asked for — including the FIRST item of a
/// resource that changed after a stopped recorder was started again, which is the item a
/// client polling that read is waiting for.
///
/// Only the types the account RECORDS are observed, so a stopped recorder records nothing
/// here either, and only this emulator's observable types
/// ([`OBSERVABLE_RESOURCE_TYPES`]) — the rest cost no read. The rules this records an item
/// for are left to the pass ([`run_recording_pass`]): what is owed here is the item, and
/// the change notification it owes with it.
///
/// Bounded like the pass a request performs ([`INLINE_PASS_ANSWERS_WITHIN`]), and taken
/// under the same claim, so a resource read that does not answer delays this request by
/// that much at most and nothing nests inside a pass already running.
pub async fn materialise_recorded_types<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    resource_types: &[&str],
) {
    observe_inline(
        callback,
        engine,
        region,
        resource_types,
        WhatWasObserved::Recorded,
    )
    .await;
}

/// Observe the resources `keys` NAMES — a `(resourceType, resourceId)` pair each — and
/// record the configuration item each one owes, for a request whose answer is about THOSE
/// resources.
///
/// What a recorder that is recording owes for a resource of a type it records is the
/// configuration item of the state that resource is in, so a read about a NAMED resource
/// observes that resource before it answers — including the first item of a resource that
/// changed after a stopped recorder was started again, which is the item a client polling
/// such a read is waiting for.
///
/// The observation is NARROWED to those resources ([`observed_resources`]), so what the
/// read costs and whether it finishes inside its bound do not depend on how many other
/// resources of the type the account holds: a read about one queue reads one queue's
/// attributes, not every queue's. Only the types the account RECORDS are observed, so a
/// stopped recorder records nothing here either, and only this emulator's observable types
/// ([`OBSERVABLE_RESOURCE_TYPES`]) — the rest cost no read.
///
/// Bounded like the whole-type observation beside it ([`INLINE_PASS_ANSWERS_WITHIN`]). It
/// takes no pump claim: the reads it makes are the named resources' own, so two of them
/// cost what they read rather than the account, and an observation of a resource that is
/// still in the state its held item records writes nothing
/// ([`super::ComAmazonawsConfigserviceStarlingdoveserviceState::record_discovered_resource`]).
pub async fn materialise_recorded_resources<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    keys: &[(String, String)],
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let now = SystemTime::now();
    // What this observation reads: the ids asked about, per observable type the account
    // records. A type the account does not record is not observed at all.
    let observing: Vec<(&'static str, BTreeSet<String>)> = {
        let store = state.lock();
        OBSERVABLE_RESOURCE_TYPES
            .into_iter()
            .filter(|observable| store.records_resource_type(observable))
            .filter_map(|observable| {
                let ids: BTreeSet<String> = keys
                    .iter()
                    .filter(|(resource_type, _)| resource_type == observable)
                    .map(|(_, resource_id)| resource_id.clone())
                    .collect();
                (!ids.is_empty()).then_some((observable, ids))
            })
            .collect()
    };
    if observing.is_empty() {
        return;
    }
    let _ = ::tokio::time::timeout(INLINE_PASS_ANSWERS_WITHIN, async {
        let mut recorded = Vec::new();
        for (resource_type, ids) in &observing {
            let observed = observed_resources(
                callback,
                region,
                now,
                vec![*resource_type],
                Some(ids),
                // The request is ABOUT these resources, so they are read whatever the
                // inventory already holds for them.
                &ObservationPlan::everything(),
            )
            .await;
            // The guard is taken to WRITE what this type's observation found and released
            // before the next type is read, so no lock is held across an await.
            let mut store = state.lock();
            for (observed_type, found) in observed {
                recorded.extend(store.record_observed_keys(observed_type, ids, found, now));
            }
        }
        {
            // A configuration item this RECORDED triggers the rules whose scope covers the
            // resource it is about, which is what owes their evaluators an invocation
            // (`super::custom_lambda_rule`).
            let mut store = state.lock();
            store.owe_change_triggered_invocations(&recorded, now);
        }
        // Each configuration item recorded is streamed to the delivery channel's Amazon SNS
        // topic, as one a pass recorded is.
        stream_recorded_item_changes(callback, engine, region, &recorded, now).await;
    })
    .await;
}

/// Observe what a recorder that has just RESUMED records, and note what it found as the
/// state recording resumed at — recording no configuration item for any of it.
///
/// Config does not record the configuration changes made while the configuration recorder
/// was stopped, and the state this observation finds is exactly what that window left
/// behind: a resource that came into existence, changed or went away while the recorder was
/// off is in a state no configuration item records, and none is written for it
/// (`super::resumed_recording`). What the recorder records from here on are the changes it
/// observes, so the next state such a resource changes into is what its next item records.
///
/// Observed the same way, and under the same bound and claim, as a request's own
/// observation ([`materialise_recorded_types`]): the one difference is what becomes of what
/// it found.
pub async fn note_state_recording_resumed_at<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    resource_types: &[&str],
) {
    observe_inline(
        callback,
        engine,
        region,
        resource_types,
        WhatWasObserved::NotRecorded,
    )
    .await;
}

/// What becomes of what one inline observation found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhatWasObserved {
    /// It is RECORDED: a configuration item per resource whose state the inventory does not
    /// already record, and the change notification each one owes.
    Recorded,
    /// It is noted as the state recording RESUMED at and recorded nowhere, because Config
    /// does not record what changed while the recorder was stopped.
    NotRecorded,
}

/// ONE inline observation of `resource_types`, performed by the request that needs it.
///
/// Both readings of an observation go through here, so what is observed — and the claim and
/// the bound it is observed under — cannot differ between them.
async fn observe_inline<Eng: Send + Sync + 'static>(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    resource_types: &[&str],
    what_was_observed: WhatWasObserved,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let now = SystemTime::now();
    let observing: Vec<&'static str> = {
        let store = state.lock();
        OBSERVABLE_RESOURCE_TYPES
            .into_iter()
            .filter(|observable| {
                resource_types.contains(observable) && store.records_resource_type(observable)
            })
            .collect()
    };
    if observing.is_empty() {
        return;
    }
    let Some(_inline) = super::PumpClaim::take(
        &state,
        |store| &mut store.recording_inline_pass,
        now,
    ) else {
        return;
    };
    let _ = ::tokio::time::timeout(INLINE_PASS_ANSWERS_WITHIN, async {
        let mut recorded = Vec::new();
        // ONE type at a time, each one's observation written as soon as it is READ: a bound
        // reached part-way through then keeps what was observed before it rather than
        // dropping all of it, so the state a resumption noted for the types it read stands
        // and the items the types it read owe are recorded. The guard is taken to write and
        // released before the next type is read, so no lock is held across an await.
        for resource_type in observing {
            // The turn's worth of already-recorded resources this observation re-reads,
            // taken under the guard for the same reason a pass takes it there.
            let plan = state
                .lock()
                .plan_observation(resource_type, RESOURCES_REFRESHED_PER_OBSERVATION);
            let observed =
                observed_resources(callback, region, now, vec![resource_type], None, &plan).await;
            let mut store = state.lock();
            for (observed_type, found) in observed {
                match what_was_observed {
                    WhatWasObserved::NotRecorded => {
                        store.note_state_at_resumption(observed_type, found);
                    }
                    WhatWasObserved::Recorded => {
                        recorded.extend(store.record_observed(observed_type, found, now));
                    }
                }
            }
        }
        {
            // A configuration item this RECORDED triggers the rules whose scope covers the
            // resource it is about, which is what owes their evaluators an invocation
            // (`super::custom_lambda_rule`).
            let mut store = state.lock();
            store.owe_change_triggered_invocations(&recorded, now);
        }
        // Each configuration item recorded is streamed to the delivery channel's Amazon SNS
        // topic, as one a pass recorded is.
        stream_recorded_item_changes(callback, engine, region, &recorded, now).await;
    })
    .await;
}

/// Start the in-process pump that runs the passes this store owes, after noting that
/// one is owed.
///
/// Called by an operation that makes a pass due — one that starts a recorder, or one
/// that writes a rule Config then evaluates — AFTER it has released the store's lock.
/// It does not change WHEN a pass happens: the pass runs at the due instant the store
/// holds, so a caller reading before it still sees the state from before the pass. At
/// most one pump runs per store, it is bounded by [`MAX_RECORDING_PASSES`] passes, and
/// it ends as soon as the store owes nothing — which is what stopping every recorder
/// does. With no async runtime to spawn onto there is no pump, and the pass is simply
/// not run: nothing a caller is told depends on it, because a pass the pump did not run
/// is performed by the next request that reports the resources of a type it records
/// ([`materialise_recorded_types`]).
///
/// A recorder that is recording keeps recording, so a pump that is no longer running
/// the passes cannot be what stops them: it holds the store's pump lease only while it
/// renews it ([`super::PumpClaim`]), and this call starts a fresh pump once that lease
/// has lapsed — which is what resumes recording after a pass panicked, was dropped with
/// the runtime that spawned it, or wedged in a call that never answered.
pub fn drive_recorder_clock<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &::std::sync::Arc<Eng>,
    region: &str,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let owed = {
        let mut store = state.lock();
        store.owe_recording_pass(SystemTime::now());
        store.recording_pass_due.is_some()
    };
    if !owed {
        return;
    }
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(claim) = super::PumpClaim::take(
        &state,
        |store| &mut store.recording_pump,
        SystemTime::now(),
    ) else {
        return;
    };

    let callback = ctx.callback().clone();
    let engine = ::std::sync::Arc::clone(engine);
    let region = region.to_string();
    runtime.spawn(async move {
        // The claim is held for as long as this pump runs and given up however it ends,
        // so the next call that makes a pass due can start a pump whatever became of
        // this one.
        let pump = claim.id();
        for _ in 0..MAX_RECORDING_PASSES {
            let Some(due) = claim
                .store()
                .lock()
                .next_recording_pass_due_or_release_pump(pump, SystemTime::now())
            else {
                break;
            };
            // Every wake-up waits, even for an instant already past, so the cap above
            // can never cost a CPU-bound spin and the runtime is handed back between
            // passes.
            let wait = due
                .duration_since(SystemTime::now())
                .unwrap_or(MIN_PASS_WAIT)
                .clamp(MIN_PASS_WAIT, RECORDING_PASS_DUE_AFTER);
            ::tokio::time::sleep(wait).await;
            // ONE pass runs as its own bounded task, because a recorder that is
            // recording KEEPS recording: what one pass did not manage to do ends that
            // pass and not the account's recording, so a pass that panicked or never
            // answered cannot be what stops a store's passes for good. Nothing a caller
            // is told depends on which pass recorded what — the next pass observes the
            // account again from scratch.
            let pass = {
                let callback = callback.clone();
                let engine = ::std::sync::Arc::clone(&engine);
                let region = region.clone();
                ::tokio::spawn(async move {
                    run_due_recording_pass(&callback, &*engine, &region, SystemTime::now()).await;
                })
            };
            let abandon = pass.abort_handle();
            if ::tokio::time::timeout(PASS_ANSWERS_WITHIN, pass).await.is_err() {
                abandon.abort();
                ::tracing::warn!(
                    budget_seconds = PASS_ANSWERS_WITHIN.as_secs(),
                    "a recording pass did not answer within its budget; it is given up \
                     and the next pass is owed as usual"
                );
            }
            // The pass this pump ran is over, however it ended, so the next one it owes
            // falls due a span from HERE: a pass that failed fast cannot spin this loop,
            // and an account whose recorders are all stopped owes none, which ends the
            // pump. What such a pass did not record is not lost — it is still owed, and
            // the observation a report about those resources performs brings the recorded
            // state up to date ([`materialise_recorded_types`]).
            claim
                .store()
                .lock()
                .note_recording_pass_performed(SystemTime::now());
        }
    });
}

/// The configuration items the recorder observes for this Region's Amazon S3 buckets,
/// or `None` when the bucket LISTING could not be read in full — which is not the same as
/// an account with no buckets.
///
/// Every member of the recorded configuration document comes from an S3 read named on
/// it; nothing else is recorded, because nothing else is observed. A read of ONE bucket's
/// feature that Amazon S3 could not answer says nothing about that bucket — the feature is
/// neither as it was nor unset — so that bucket goes unread ([`ObservedResources::unread`])
/// rather than being recorded with the unread feature absent, which would record a state the
/// bucket was never in; the buckets that WERE read are recorded, and the unread one is
/// reported neither as recorded nor as gone. The ONE
/// failure that is an ANSWER about the bucket is the documented refusal that says the
/// feature is not configured ([`names_no_tag_set`]).
async fn observed_s3_buckets(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
    plan: &ObservationPlan,
) -> Option<ObservedResources> {
    let client = s3_client(callback, region);
    let listing_client = s3_client(callback, BUCKET_CREATION_DATE_ENDPOINT_REGION);
    // "Limits the response to buckets that are located in the specified Amazon Web
    // Services Region" (`ListBucketsRequest$BucketRegion`): a configuration recorder
    // records the resources of ONE Region, the one its own account and Region stand for —
    // which this listing narrows itself to, from the Region each entry reports, rather than by
    // that parameter. The ENDPOINT it is read through is the one that reports a bucket's
    // creation date ([`BUCKET_CREATION_DATE_ENDPOINT_REGION`]), because that date is the one
    // member of the recorded configuration document the listing answers for: read through this
    // recorder's own Region instead, the date would move every time a bucket configuration was
    // written, and each move would be recorded as a further state of a bucket that was never
    // created again — and the `bucket-region` parameter cannot be stated to that endpoint,
    // since it is served by the corresponding Region's own endpoint alone.
    //
    // The listing is PAGED (`ListBucketsOutput$ContinuationToken`: "a token that you can
    // use in a subsequent request to fetch the next page"), and a pass follows the token
    // so an account holding more buckets than one page is observed in full. A listing this
    // pass could not read to its end says nothing about what the account holds — every
    // bucket past the last page it read would look gone — so it is answered as an unread
    // listing rather than as a complete one.
    let mut buckets: Vec<::aws_sdk_s3::types::Bucket> = Vec::new();
    let mut continuation_token: Option<String> = None;
    let mut read_in_full = false;
    for _ in 0..MAX_BUCKET_PAGES {
        let page = match listing_client
            .list_buckets()
            // The EMPTY prefix, which "matches every bucket name" and is what makes each entry
            // report the Region it lives in: "BucketRegion indicates the Amazon Web Services
            // region where the bucket is located. If the request contains at least one valid
            // parameter, it is included in the response" (`Bucket$BucketRegion`). The listing is
            // narrowed to this recorder's Region BELOW, from that member, rather than by the
            // `bucket-region` parameter: that parameter is served by the corresponding Region's
            // own endpoint alone ("requests with bucket-region specified must be made to the
            // corresponding regional endpoint"), and this listing is deliberately read through
            // the endpoint that reports a stable creation date instead.
            .prefix("")
            .set_continuation_token(continuation_token.clone())
            .send()
            .await
        {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read this account's S3 buckets"
                );
                return None;
            }
        };
        // "A configuration recorder records the resources of ONE Region": the buckets of any
        // other are no part of what this recorder observes.
        buckets.extend(
            page.buckets()
                .iter()
                .filter(|bucket| bucket.bucket_region() == Some(region))
                .cloned(),
        );
        continuation_token = page.continuation_token;
        if continuation_token.is_none() {
            read_in_full = true;
            break;
        }
    }
    if !read_in_full {
        ::tracing::warn!(
            pages = MAX_BUCKET_PAGES,
            "the configuration recorder stopped short of this account's whole S3 bucket \
             listing"
        );
        return None;
    }

    let mut observed = Vec::new();
    let mut unread: BTreeSet<String> = BTreeSet::new();
    for bucket in &buckets {
        let Some(name) = bucket.name() else {
            continue;
        };
        // An observation narrowed to named resources reads those alone
        // ([`observed_resources`]).
        if only.is_some_and(|wanted| !wanted.contains(name)) {
            continue;
        }
        // And one about the whole type re-reads the resources it already holds an item for
        // in TURNS ([`ObservationPlan`]): a bucket whose turn this is not is spoken about
        // and not read, so its held item stands and it is not reported gone either.
        if !plan.reads(name) {
            unread.insert(name.to_string());
            continue;
        }
        // `GetBucketVersioning`'s `Status`, absent for a bucket whose versioning has
        // never been set — which Amazon S3 reports by answering without one.
        let versioning = match client.get_bucket_versioning().bucket(name).send().await {
            Ok(answer) => answer.status().map(|status| status.as_str().to_string()),
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an S3 bucket's versioning"
                );
                unread.insert(name.to_string());
                continue;
            }
        };
        // `GetBucketEncryption`'s `ServerSideEncryptionConfiguration`, as the default
        // algorithm each of its rules applies.
        let encryption_algorithms: Vec<String> = match client
            .get_bucket_encryption()
            .bucket(name)
            .send()
            .await
        {
            Ok(answer) => answer
                .server_side_encryption_configuration
                .map(|configuration| {
                    configuration
                        .rules
                        .iter()
                        .filter_map(|rule| {
                            rule.apply_server_side_encryption_by_default
                                .as_ref()
                                .map(|default| default.sse_algorithm.as_str().to_string())
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an S3 bucket's default \
                     encryption"
                );
                unread.insert(name.to_string());
                continue;
            }
        };
        // `GetBucketLogging`'s `LoggingEnabled`, absent for a bucket server access logging
        // is not enabled on — which Amazon S3 reports by answering without one.
        let logging = match client.get_bucket_logging().bucket(name).send().await {
            Ok(answer) => answer.logging_enabled,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an S3 bucket's logging"
                );
                unread.insert(name.to_string());
                continue;
            }
        };
        // `GetBucketReplication`'s `ReplicationConfiguration`. A bucket that carries no
        // replication configuration at all is reported by a refusal of Amazon S3's own
        // ([`names_no_replication_configuration`]), which is an ANSWER about the bucket: it
        // has no replication rule.
        let replication = match client.get_bucket_replication().bucket(name).send().await {
            Ok(answer) => answer.replication_configuration,
            Err(error) if names_no_replication_configuration(&error) => None,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an S3 bucket's replication"
                );
                unread.insert(name.to_string());
                continue;
            }
        };
        // `GetBucketTagging`'s `TagSet`: the tags a rule's scope can narrow by. A bucket
        // carrying no tag set at all is reported by a refusal of Amazon S3's own
        // ([`names_no_tag_set`]), which is an ANSWER about the bucket: it carries no tag.
        let tags: BTreeMap<String, String> = match client
            .get_bucket_tagging()
            .bucket(name)
            .send()
            .await
        {
            Ok(answer) => answer
                .tag_set
                .into_iter()
                .map(|tag| (tag.key, tag.value))
                .collect(),
            Err(error) if names_no_tag_set(&error) => BTreeMap::new(),
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an S3 bucket's tags"
                );
                unread.insert(name.to_string());
                continue;
            }
        };

        // The configuration item Config records for a bucket: the bucket's own
        // identity in `configuration`, and each feature's configuration as a
        // `supplementaryConfiguration` block, which is "a string to string map ...
        // Config returns ... for certain resource types to supplement the information
        // returned for the configuration field", each value a JSON document.
        let configuration = ::serde_json::json!({
            "name": name,
            // "Date the bucket was created" (`Bucket$CreationDate`, from `ListBuckets`).
            "creationDate": bucket
                .creation_date()
                .and_then(|at| at.fmt(::aws_smithy_types::date_time::Format::DateTime).ok()),
        });
        let mut supplementary: BTreeMap<String, String> = BTreeMap::new();
        supplementary.insert(
            BUCKET_VERSIONING_BLOCK.to_string(),
            // A bucket whose versioning has never been set is recorded as being in the
            // state it IS in rather than as carrying no status at all
            // ([`VERSIONING_STATUS_OFF`]).
            ::serde_json::json!({
                "status": versioning.as_deref().unwrap_or(VERSIONING_STATUS_OFF),
            })
            .to_string(),
        );
        supplementary.insert(
            BUCKET_ENCRYPTION_BLOCK.to_string(),
            ::serde_json::json!({
                "rules": encryption_algorithms
                    .iter()
                    .map(|algorithm| ::serde_json::json!({
                        "applyServerSideEncryptionByDefault": { "sseAlgorithm": algorithm },
                    }))
                    .collect::<Vec<::serde_json::Value>>(),
            })
            .to_string(),
        );
        supplementary.insert(
            BUCKET_LOGGING_BLOCK.to_string(),
            ::serde_json::json!({
                BUCKET_LOGGING_DESTINATION: logging
                    .as_ref()
                    .map(|logging| logging.target_bucket.clone()),
                "logFilePrefix": logging
                    .as_ref()
                    .map(|logging| logging.target_prefix.clone()),
            })
            .to_string(),
        );
        supplementary.insert(
            BUCKET_REPLICATION_BLOCK.to_string(),
            ::serde_json::json!({
                "roleARN": replication.as_ref().map(|replication| replication.role.clone()),
                BUCKET_REPLICATION_RULES: recorded_replication_rules(replication.as_ref()),
            })
            .to_string(),
        );

        observed.push(DiscoveredResourceEntry {
            resource_type: S3_BUCKET_RESOURCE_TYPE.to_string(),
            // Config identifies a bucket by its name, which is both the resource id and
            // the resource name of its configuration item.
            resource_id: name.to_string(),
            resource_name: Some(name.to_string()),
            // A bucket's ARN is the one its name derives (`recorded_resource_arn`), and
            // no S3 read above reports one, so none is stored for it.
            arn: None,
            deleted_at: None,
            // The schema version of a configuration item Config itself recorded is not
            // one a caller supplied, and this emulator has no catalogue of them, so none
            // is reported rather than an invented one.
            schema_version_id: None,
            configuration: Some(configuration.to_string()),
            supplementary_configuration: supplementary,
            tags,
            first_recorded_at: Some(now),
            last_recorded_at: Some(now),
            // No S3 read above reports another resource this bucket is linked to, so the
            // item records no relationship rather than one nothing observed.
            relationships: Vec::new(),
            // The states this bucket has already left are kept by the store's own write
            // path, which carries them over from the item this one replaces.
            history: Vec::new(),
        });
    }
    Some(ObservedResources {
        read: observed,
        unread,
    })
}

/// The configuration items the recorder observes for this Region's Amazon SQS queues, or
/// `None` when the queue LISTING could not be read in full — which is not the same as an
/// account with no queues.
///
/// Every member of the recorded configuration document comes from an Amazon SQS read named
/// on it; nothing else is recorded, because nothing else is observed. A queue one of those
/// reads could not answer for goes unread, and is named as such
/// ([`ObservedResources::unread`]): no item is assembled from a read that failed, because it
/// would record a state the queue was never in, and the write this feeds reports that queue
/// neither as recorded nor as gone — while the queues that WERE read are recorded.
async fn observed_sqs_queues(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
    plan: &ObservationPlan,
) -> Option<ObservedResources> {
    let client = sqs_client(callback, region);
    // "Returns a list of your queues in the current region" (`ListQueues`): a
    // configuration recorder records the resources of ONE Region, the one its own account
    // and Region stand for, which is the Region this client is built for.
    //
    // The listing is PAGED (`ListQueuesResult$NextToken`: "Pagination token to include in
    // the next request"), and a pass follows the token so an account holding more queues
    // than one page is observed in full. A listing this pass could not read to its end
    // says nothing about what the account holds — every queue past the last page it read
    // would look gone — so it is answered as an unread listing rather than as a complete
    // one.
    let mut queue_urls: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut read_in_full = false;
    for _ in 0..MAX_QUEUE_PAGES {
        let page = match client
            .list_queues()
            .set_next_token(next_token.clone())
            .send()
            .await
        {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read this account's Amazon SQS queues"
                );
                return None;
            }
        };
        queue_urls.extend(page.queue_urls().iter().cloned());
        next_token = page.next_token;
        if next_token.is_none() {
            read_in_full = true;
            break;
        }
    }
    if !read_in_full {
        ::tracing::warn!(
            pages = MAX_QUEUE_PAGES,
            "the configuration recorder stopped short of this account's whole Amazon SQS \
             queue listing"
        );
        return None;
    }

    let mut observed = Vec::new();
    let mut unread: BTreeSet<String> = BTreeSet::new();
    for queue_url in &queue_urls {
        let queue_url = queue_url.as_str();
        // An observation NARROWED to named resources reads THOSE resources and no others:
        // what another queue's attributes are says nothing about the ones asked about, and
        // reading them all would make what one resource's configuration item costs depend
        // on how many queues the account holds (`observed_resources`).
        if only.is_some_and(|wanted| !wanted.contains(queue_url)) {
            continue;
        }
        // And one about the whole type re-reads what it already holds an item for in TURNS,
        // for the same reason ([`ObservationPlan`]).
        if !plan.reads(queue_url) {
            unread.insert(queue_url.to_string());
            continue;
        }
        // "The queue name" is the last segment of a queue's url
        // (`https://sqs.<region>.amazonaws.com/<account>/<name>`), and it is the queue's
        // custom name; the url itself is how Amazon SQS addresses the queue and is what
        // identifies it, so it is the id the configuration item records.
        let Some(name) = queue_url.rsplit('/').next().filter(|name| !name.is_empty()) else {
            continue;
        };
        // `GetQueueAttributes`' `Attributes`, asked for in full and recorded as the
        // queue's configuration where the attribute is one.
        //
        // Keyed in the attribute names' own order rather than in the order Amazon SQS'
        // client handed them over: that client answers an UNORDERED map, which hands the
        // same attributes over in a different order each time it is read, and the
        // document below is rendered in the order its members are written. A document
        // whose member order moved would record a state the resource never left.
        let attributes: BTreeMap<String, String> = match client
            .get_queue_attributes()
            .queue_url(queue_url)
            .attribute_names(::aws_sdk_sqs::types::QueueAttributeName::All)
            .send()
            .await
        {
            Ok(answer) => answer
                .attributes
                .unwrap_or_default()
                .into_iter()
                .map(|(attribute, value)| (attribute.as_str().to_string(), value))
                .collect(),
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an Amazon SQS queue's attributes"
                );
                // A queue the LISTING reported and this read could not answer for says
                // nothing about that queue: it is neither in the state an item would record
                // nor gone. It is named as unread, so the write this feeds records no item
                // for it and does not report it gone either — while the queues this
                // observation DID read are recorded.
                unread.insert(queue_url.to_string());
                continue;
            }
        };
        // The document's members are written in the catalogue's own order, so observing
        // an unchanged queue twice renders the SAME document — see
        // [`RECORDED_QUEUE_ATTRIBUTES`].
        let mut configuration = ::serde_json::Map::new();
        for attribute in RECORDED_QUEUE_ATTRIBUTES {
            if let Some(value) = attributes.get(attribute) {
                configuration.insert(
                    attribute.to_string(),
                    ::serde_json::Value::String(value.clone()),
                );
            }
        }
        // The `QueueArn` attribute Amazon SQS itself reports for the queue, which is the
        // ARN its configuration item carries: an ARN the owning service stated is the one
        // the resource has.
        let queue_arn = attributes.get(QUEUE_ARN_ATTRIBUTE).cloned();
        // `ListQueueTags`' `Tags`: the tags a rule's scope can narrow by. Amazon SQS
        // answers a queue carrying no tag with an answer holding none, so a read that
        // FAILED says nothing about the queue's tags and leaves it unread.
        let tags: BTreeMap<String, String> = match client
            .list_queue_tags()
            .queue_url(queue_url)
            .send()
            .await
        {
            Ok(answer) => answer.tags.unwrap_or_default().into_iter().collect(),
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an Amazon SQS queue's tags"
                );
                unread.insert(queue_url.to_string());
                continue;
            }
        };

        observed.push(DiscoveredResourceEntry {
            resource_type: SQS_QUEUE_RESOURCE_TYPE.to_string(),
            resource_id: queue_url.to_string(),
            resource_name: Some(name.to_string()),
            // The ARN Amazon SQS reported for the queue.
            arn: queue_arn,
            deleted_at: None,
            // The schema version of a configuration item Config itself recorded is not one
            // a caller supplied, and this emulator has no catalogue of them, so none is
            // reported rather than an invented one.
            schema_version_id: None,
            configuration: Some(::serde_json::Value::Object(configuration).to_string()),
            // Amazon SQS reports a queue's whole configuration through one call, so there
            // is no further block to supplement it with.
            supplementary_configuration: BTreeMap::new(),
            tags,
            first_recorded_at: Some(now),
            last_recorded_at: Some(now),
            // No Amazon SQS read above reports another resource this queue is linked to,
            // so the item records no relationship rather than one nothing observed.
            relationships: Vec::new(),
            // The states this queue has already left are kept by the store's own write
            // path, which carries them over from the item this one replaces.
            history: Vec::new(),
        });
    }
    Some(ObservedResources {
        read: observed,
        unread,
    })
}

/// An Amazon SQS client over the in-process callback, built the way [`s3_client`] is: the
/// emulator supplies the transport, so there is nothing to retry, time out, cache an
/// identity for or watch for a stalled stream.
fn sqs_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_sqs::Client {
    let config = ::aws_sdk_sqs::Config::builder()
        .behavior_version(::aws_sdk_sqs::config::BehaviorVersion::latest())
        .region(::aws_sdk_sqs::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://sqs.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_sqs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_sqs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_sqs::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_sqs::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_sqs::Client::from_conf(config)
}

/// The error code Amazon S3 answers a read of a bucket's tag set with when the bucket
/// carries none at all: "GetBucketTagging has the following special error: Error code:
/// NoSuchTagSet" (that operation's own documentation). It is the one failure of a bucket
/// feature read that STATES the feature is not configured, rather than leaving it unread.
const NO_TAG_SET_ERROR_CODE: &str = "NoSuchTagSet";

/// Whether `error` is Amazon S3 ANSWERING that the bucket carries no tag set
/// ([`NO_TAG_SET_ERROR_CODE`]) — an observation of the bucket's tags, namely that it has
/// none — as opposed to a read that failed and so says nothing about the bucket.
///
/// Every other failure, a refusal of the read and a transport fault alike, leaves the
/// bucket unobserved: a configuration item assembled from it would record a state the
/// bucket was never in (its tags dropped, its versioning unset).
fn names_no_tag_set<E: ::aws_sdk_s3::error::ProvideErrorMetadata>(error: &E) -> bool {
    error.code() == Some(NO_TAG_SET_ERROR_CODE)
}

/// The error code Amazon S3 answers a read of a bucket's replication configuration with
/// when the bucket carries none at all (`GetBucketReplication`'s own special error,
/// `ReplicationConfigurationNotFoundError`). Like [`NO_TAG_SET_ERROR_CODE`] it STATES that
/// the feature is not configured, rather than leaving it unread.
const NO_REPLICATION_CONFIGURATION_ERROR_CODE: &str = "ReplicationConfigurationNotFoundError";

/// Whether `error` is Amazon S3 ANSWERING that the bucket carries no replication
/// configuration ([`NO_REPLICATION_CONFIGURATION_ERROR_CODE`]) — an observation of the
/// bucket's replication, namely that it has none — as opposed to a read that failed and so
/// says nothing about the bucket.
fn names_no_replication_configuration<E: ::aws_sdk_s3::error::ProvideErrorMetadata>(
    error: &E,
) -> bool {
    error.code() == Some(NO_REPLICATION_CONFIGURATION_ERROR_CODE)
}

/// The rules the recorded replication block carries: each rule of `configuration` as the
/// configuration item records it — its identifier, the object scope it applies to, and
/// whether Amazon S3 applies it — and no rule at all for a bucket that carries no
/// replication configuration.
//
// `ReplicationRule$Prefix` is deprecated in the API in favour of `Filter` — "This member has
// been deprecated. Please use Filter instead" — and the SDK marks the field so. It is still
// what a rule written in the EARLIER schema states its object scope as, so a recorded item
// carries it where the rule does.
#[allow(deprecated)]
fn recorded_replication_rules(
    configuration: Option<&::aws_sdk_s3::types::ReplicationConfiguration>,
) -> Vec<::serde_json::Value> {
    configuration
        .map(|configuration| {
            configuration
                .rules
                .iter()
                .map(|rule| {
                    ::serde_json::json!({
                        "id": rule.id,
                        "prefix": rule.prefix,
                        BUCKET_REPLICATION_RULE_STATUS: rule.status.as_str(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An S3 client over the in-process callback, addressed to the endpoint of `region`.
///
/// The callback is the framework's seam for calling another emulated service: it routes
/// in process and signs with the emulator's own credentials, so no network client is
/// configured here. Path-style addressing is what the emulated S3 service routes on (its
/// operations are bound under a `{Bucket}` path label), and the host is built from the
/// fixed service label and the Region this client SIGNS for — never from a host, a path or
/// any other value a caller sent.
///
/// The endpoint and the credential scope name the SAME Region, because a SigV4 credential
/// scope says which Region's endpoint the request was built for: a call signed for one
/// Region and addressed at another Region's endpoint presents a scope that endpoint does
/// not sign under, so Amazon S3 refuses it for its authorization header
/// (`AuthorizationHeaderMalformed`) instead of serving it — and a bucket is served only at
/// the endpoint of the Region it was created in. So the observation of a bucket, the read
/// of a delivery bucket's own authorization and the write a delivery makes are each
/// addressed where that Region's buckets live.
///
/// That is the workspace's ONE construction of this hop
/// (`service_common::s3_client`), which every service that reaches the object store in
/// process is to be migrated onto, so no two of them configure it differently.
pub(crate) fn s3_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_s3::Client {
    ::service_common::s3_client::s3_client(callback, region)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Scope;
    use crate::state::OWNER_AWS;

    /// A recorded S3 bucket whose configuration item carries `versioning` as its
    /// versioning status and `algorithms` as the default encryption algorithms in force,
    /// each in the `supplementaryConfiguration` block Config records it in.
    fn bucket(
        name: &str,
        versioning: Option<&str>,
        algorithms: &[&str],
        tags: &[(&str, &str)],
    ) -> RecordedResource {
        let supplementary = BTreeMap::from([
            (
                BUCKET_VERSIONING_BLOCK.to_string(),
                ::serde_json::json!({ "status": versioning }),
            ),
            (
                BUCKET_ENCRYPTION_BLOCK.to_string(),
                ::serde_json::json!({
                    "rules": algorithms
                        .iter()
                        .map(|algorithm| ::serde_json::json!({
                            "applyServerSideEncryptionByDefault": {
                                "sseAlgorithm": algorithm,
                            },
                        }))
                        .collect::<Vec<::serde_json::Value>>(),
                }),
            ),
        ]);
        RecordedResource {
            resource_type: S3_BUCKET_RESOURCE_TYPE.to_string(),
            resource_id: name.to_string(),
            recorded: RecordedConfiguration {
                configuration: ::serde_json::json!({ "name": name }),
                supplementary,
            },
            captured_at: SystemTime::UNIX_EPOCH,
            tags: tags
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        }
    }

    /// One row of the verdict table: what it is called, the managed rule's identifier,
    /// the bucket's recorded versioning status, its default encryption algorithms and
    /// the verdict the rule must place it at.
    type VerdictCase = (
        &'static str,
        &'static str,
        Option<&'static str>,
        &'static [&'static str],
        &'static str,
    );

    /// Each managed rule's verdict comes from the configuration item's own members, so
    /// the rows differ along what the recorder recorded: the versioning status (never
    /// set, suspended, enabled) and the default encryption algorithms (none, one).
    ///
    /// `S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED` is the entry this issue did not cite.
    #[test]
    fn a_managed_rule_places_a_recorded_resource_from_its_configuration_item() {
        let cases: [VerdictCase; 8] = [
            (
                "versioning never set",
                "S3_BUCKET_VERSIONING_ENABLED",
                None,
                &[],
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "versioning suspended",
                "S3_BUCKET_VERSIONING_ENABLED",
                Some("Suspended"),
                &[],
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "versioning enabled",
                "S3_BUCKET_VERSIONING_ENABLED",
                Some("Enabled"),
                &[],
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "versioning enabled and the bucket encrypted",
                "S3_BUCKET_VERSIONING_ENABLED",
                Some("Enabled"),
                &["AES256"],
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "no default encryption",
                "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
                None,
                &[],
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "SSE-S3 default encryption",
                "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
                None,
                &["AES256"],
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "SSE-KMS default encryption",
                "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
                Some("Enabled"),
                &["aws:kms"],
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "an encryption rule naming no algorithm",
                "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
                None,
                &[""],
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
        ];

        for (case, identifier, versioning, algorithms, expected) in cases {
            let managed = MANAGED_RULES
                .iter()
                .find(|managed| managed.identifier == identifier)
                .unwrap_or_else(|| panic!("case {case:?}: {identifier} is not in the catalogue"));
            let recorded = bucket("a-bucket", versioning, algorithms, &[]);
            let parameters = RuleParameters::default();
            let placed = (managed.verdict)(&recorded.subject(&parameters));
            assert_eq!(
                placed, expected,
                "case {case:?}: expected {identifier} to place the bucket at {expected}, \
                 got {placed:?}"
            );
        }
    }

    /// A recorded API Gateway v2 stage whose configuration item carries `default_route` as
    /// its default route settings document.
    fn stage(arn: &str, default_route: ::serde_json::Value) -> RecordedResource {
        let configuration = ::serde_json::json!({
            "stageName": "a-stage",
            crate::state::observed_apigatewayv2::STAGE_DEFAULT_ROUTE_SETTINGS: default_route,
        });
        RecordedResource {
            resource_type: crate::state::observed_apigatewayv2::APIGATEWAYV2_STAGE_RESOURCE_TYPE
                .to_string(),
            resource_id: arn.to_string(),
            recorded: RecordedConfiguration {
                configuration,
                supplementary: BTreeMap::new(),
            },
            captured_at: SystemTime::UNIX_EPOCH,
            tags: BTreeMap::new(),
        }
    }

    /// `API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED` places a recorded stage from
    /// the detailed-metrics preference of its DEFAULT route settings and from nothing else.
    ///
    /// The rows differ along what those settings carry: the preference on, off, absent, the
    /// settings absent altogether, and the preference carried under the PER-ROUTE settings
    /// instead — which say nothing about the default route.
    #[test]
    fn the_detailed_metrics_check_places_a_stage_by_its_default_route_settings() {
        let cases: [(&str, ::serde_json::Value, &str); 6] = [
            (
                "detailed metrics on",
                ::serde_json::json!({ "detailedMetricsEnabled": true }),
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "detailed metrics on, beside other route settings",
                ::serde_json::json!({
                    "detailedMetricsEnabled": true,
                    "throttlingBurstLimit": 100,
                    "loggingLevel": "INFO",
                }),
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "detailed metrics off",
                ::serde_json::json!({ "detailedMetricsEnabled": false }),
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "default route settings carrying no such preference",
                ::serde_json::json!({ "throttlingRateLimit": 10.0 }),
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "no default route settings at all",
                ::serde_json::Value::Null,
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "the preference as a string rather than a boolean",
                ::serde_json::json!({ "detailedMetricsEnabled": "true" }),
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
        ];

        let managed = MANAGED_RULES
            .iter()
            .find(|managed| {
                managed.identifier == "API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED"
            })
            .expect("API_GWV2_STAGE_DEFAULT_ROUTE_DETAILED_METRICS_ENABLED is in the catalogue");
        assert_eq!(
            managed.resource_type,
            Some(crate::state::observed_apigatewayv2::APIGATEWAYV2_STAGE_RESOURCE_TYPE),
            "the rule judges API Gateway v2 stages alone, got {:?}",
            managed.resource_type
        );

        for (case, default_route, expected) in cases {
            let recorded = stage(
                "arn:aws:apigateway:us-west-2::/apis/a1b2c3d4e5/stages/a-stage",
                default_route,
            );
            let parameters = RuleParameters::default();
            let placed = (managed.verdict)(&recorded.subject(&parameters));
            assert_eq!(
                placed, expected,
                "case {case:?}: expected the stage placed at {expected}, got {placed:?}"
            );
        }
    }

    /// A recorded ACM certificate whose configuration item carries `key_algorithm` as the
    /// algorithm its key pair was generated with, or no such member when there is none.
    fn certificate(arn: &str, key_algorithm: Option<&str>) -> RecordedResource {
        let mut configuration = ::serde_json::json!({ "certificateArn": arn });
        if let Some(key_algorithm) = key_algorithm {
            configuration[crate::state::observed_acm::CERTIFICATE_KEY_ALGORITHM] =
                ::serde_json::json!(key_algorithm);
        }
        RecordedResource {
            resource_type: crate::state::observed_acm::ACM_CERTIFICATE_RESOURCE_TYPE.to_string(),
            resource_id: arn.to_string(),
            recorded: RecordedConfiguration {
                configuration,
                supplementary: BTreeMap::new(),
            },
            captured_at: SystemTime::UNIX_EPOCH,
            tags: BTreeMap::new(),
        }
    }

    /// `ACM_CERTIFICATE_RSA_CHECK` places a recorded certificate from the key it was issued
    /// over and from nothing else: compliant exactly while that key is an RSA key of at
    /// least the length the rule requires.
    ///
    /// The rows differ along the key algorithm the recorder recorded — every RSA size and
    /// every curve `com.amazonaws.acm#KeyAlgorithm` declares, each in the enum's
    /// underscored spelling and in the X.509 descriptor ACM reports, plus a certificate
    /// whose item carries no key algorithm at all.
    #[test]
    fn the_rsa_check_places_a_certificate_by_the_key_it_was_issued_over() {
        let cases: [(&str, Option<&str>, &str); 10] = [
            (
                "a 1024-bit key, the enum spelling",
                Some("RSA_1024"),
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "a 1024-bit key, as ACM reports it",
                Some("RSA-1024"),
                COMPLIANCE_TYPE_NON_COMPLIANT,
            ),
            (
                "the shortest compliant key",
                Some("RSA_2048"),
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            (
                "the shortest compliant key, as ACM reports it",
                Some("RSA-2048"),
                COMPLIANCE_TYPE_COMPLIANT,
            ),
            ("a 3072-bit key", Some("RSA_3072"), COMPLIANCE_TYPE_COMPLIANT),
            ("a 4096-bit key", Some("RSA-4096"), COMPLIANCE_TYPE_COMPLIANT),
            (
                "a P-256 key pair",
                Some("EC_prime256v1"),
                COMPLIANCE_TYPE_NOT_APPLICABLE,
            ),
            (
                "a P-384 key pair, as ACM reports it",
                Some("EC-secp384r1"),
                COMPLIANCE_TYPE_NOT_APPLICABLE,
            ),
            (
                "a P-521 key pair",
                Some("EC_secp521r1"),
                COMPLIANCE_TYPE_NOT_APPLICABLE,
            ),
            ("no key algorithm recorded", None, COMPLIANCE_TYPE_NOT_APPLICABLE),
        ];

        let managed = MANAGED_RULES
            .iter()
            .find(|managed| managed.identifier == "ACM_CERTIFICATE_RSA_CHECK")
            .expect("ACM_CERTIFICATE_RSA_CHECK is in the catalogue");
        assert_eq!(
            managed.resource_type,
            Some(crate::state::observed_acm::ACM_CERTIFICATE_RESOURCE_TYPE),
            "the rule judges ACM certificates alone, got {:?}",
            managed.resource_type
        );

        for (case, key_algorithm, expected) in cases {
            let recorded = certificate(
                "arn:aws:acm:us-west-2:000000000000:certificate/ab-cd",
                key_algorithm,
            );
            let parameters = RuleParameters::default();
            let placed = (managed.verdict)(&recorded.subject(&parameters));
            assert_eq!(
                placed, expected,
                "case {case:?}: expected the certificate placed at {expected}, got {placed:?}"
            );
        }
    }

    /// Only a rule Amazon Web Services owns and whose implementation is in the
    /// catalogue is evaluated; the rows differ along the owner and the identifier.
    #[test]
    fn a_rule_this_emulator_cannot_evaluate_has_no_managed_implementation() {
        let cases: [(&str, &str, Option<&str>, bool); 5] = [
            ("a managed rule in the catalogue", OWNER_AWS, Some("S3_BUCKET_VERSIONING_ENABLED"), true),
            (
                "the same identifier, whitespace padded",
                OWNER_AWS,
                Some(" S3_BUCKET_VERSIONING_ENABLED "),
                true,
            ),
            (
                "a managed rule this emulator cannot evaluate",
                OWNER_AWS,
                Some("IAM_PASSWORD_POLICY"),
                false,
            ),
            (
                "a custom Lambda rule",
                "CUSTOM_LAMBDA",
                Some("arn:aws:lambda:us-east-1:000000000000:function:judge"),
                false,
            ),
            ("a rule with no source identifier", OWNER_AWS, None, false),
        ];

        for (case, owner, identifier, expected) in cases {
            let source = Source {
                owner: owner.to_string(),
                source_identifier: identifier.map(ToString::to_string),
                source_details: None,
                custom_policy_details: None,
            };
            let found = managed_rule_of(&source).is_some();
            assert_eq!(
                found, expected,
                "case {case:?}: expected an implementation to be found: {expected}, got {found}"
            );
        }
    }

    /// A rule's scope is what decides WHICH recorded resources it places; the rows
    /// differ along which member of the scope narrows and whether the resource matches.
    #[test]
    fn a_scope_covers_the_recorded_resources_it_narrows_to() {
        let recorded = bucket(
            "the-bucket",
            Some("Enabled"),
            &["AES256"],
            &[("stage", "prod")],
        );
        let scope = |types: Option<&[&str]>, id: Option<&str>, tag: Option<(&str, &str)>| Scope {
            compliance_resource_types: types
                .map(|types| types.iter().map(ToString::to_string).collect()),
            compliance_resource_id: id.map(ToString::to_string),
            tag_key: tag.map(|(key, _)| key.to_string()),
            tag_value: tag.map(|(_, value)| value.to_string()),
            // Narrows nothing: see [`scope_covers_recorded`].
            service_principals: None,
        };
        let cases: [(&str, Option<Scope>, bool); 8] = [
            ("no scope at all", None, true),
            (
                "the resource type it records",
                Some(scope(Some(&[S3_BUCKET_RESOURCE_TYPE]), None, None)),
                true,
            ),
            (
                "another resource type",
                Some(scope(Some(&["AWS::SQS::Queue"]), None, None)),
                false,
            ),
            (
                "the resource type and this resource's id",
                Some(scope(Some(&[S3_BUCKET_RESOURCE_TYPE]), Some("the-bucket"), None)),
                true,
            ),
            (
                "the resource type and another resource's id",
                Some(scope(
                    Some(&[S3_BUCKET_RESOURCE_TYPE]),
                    Some("another-bucket"),
                    None,
                )),
                false,
            ),
            (
                "a tag the resource carries, with its value",
                Some(scope(None, None, Some(("stage", "prod")))),
                true,
            ),
            (
                "a tag the resource carries, with another value",
                Some(scope(None, None, Some(("stage", "dev")))),
                false,
            ),
            (
                "a tag the resource does not carry",
                Some(scope(None, None, Some(("owner", "platform")))),
                false,
            ),
        ];

        for (case, scope, expected) in cases {
            let covers = scope_covers_recorded(scope.as_ref(), &recorded);
            assert_eq!(
                covers, expected,
                "case {case:?}: expected the scope to cover the recorded bucket: \
                 {expected}, got {covers}"
            );
        }
    }

    /// The account-wide rule the rows below write, and the instant Config invoked its
    /// pass at: a fixed instant, so what each row asks is decided by the span it moves
    /// the clock on by and by nothing else.
    const ACCOUNT_RULE: &str = "account-guardrail";

    /// An `ACTIVE` account-wide managed rule Config invoked an evaluation pass for at
    /// `at`, holding no verdict yet.
    fn account_wide_rule(at: SystemTime) -> crate::state::ConfigRuleEntry {
        crate::state::ConfigRuleEntry {
            name: ACCOUNT_RULE.to_string(),
            arn: format!("arn:aws:config:us-east-1:000000000000:config-rule/{ACCOUNT_RULE}"),
            id: ACCOUNT_RULE.to_string(),
            description: None,
            scope: None,
            source: Source {
                owner: OWNER_AWS.to_string(),
                source_identifier: Some("IAM_PASSWORD_POLICY".to_string()),
                source_details: None,
                custom_policy_details: None,
            },
            input_parameters: None,
            maximum_execution_frequency: None,
            state: CONFIG_RULE_STATE_ACTIVE.to_string(),
            evaluation_modes: crate::state::default_evaluation_modes(),
            rule_evaluation_visibility: None,
            created_by: None,
            created_at: at,
            tags: crate::state::TagSet::new(),
            evaluation_results: BTreeMap::new(),
            evaluation: crate::state::RuleEvaluationEntry::invoked_at(at),
        }
    }

    /// The account as the service that owns that part of its configuration reported it:
    /// an account that has set no password policy, which is a configuration an
    /// account-wide rule is evaluated against.
    fn observed_account_without_a_password_policy() -> crate::state::ObservedAccount {
        crate::state::ObservedAccount {
            iam: Some(crate::state::ObservedIamAccount {
                password_policy: None,
            }),
            trails: None,
        }
    }

    /// The pass a rule's write invoked stays OWED until a pass has EVALUATED that rule:
    /// a pass reaching the rule before the instant it may be evaluated at records no
    /// verdict, and the clock moving past that instant records none either — so what
    /// discharges the pass is the evaluation and nothing else. Once a pass has evaluated
    /// the rule, no further pass is owed for it.
    ///
    /// The rows differ along how far the clock has moved past the invocation when the
    /// pass reaches the rule: at the invocation itself, a millisecond before the pass may
    /// evaluate it, exactly when it may, and well past it.
    #[test]
    fn an_invoked_evaluation_pass_stays_owed_until_a_pass_has_evaluated_the_rule() {
        let invoked_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let settles_after = crate::state::RULE_EVALUATION_SETTLE_AFTER;
        let cases: [(&str, Duration); 4] = [
            ("the pass reaches the rule at the invocation", Duration::ZERO),
            (
                "one millisecond before the rule may be evaluated",
                settles_after - Duration::from_millis(1),
            ),
            ("exactly when the rule may be evaluated", settles_after),
            ("a minute past it", Duration::from_secs(60)),
        ];

        for (case, elapsed) in cases {
            // A pass evaluates a rule once the span its invocation completes after has
            // elapsed, which is what each row's span decides.
            let evaluated = elapsed >= settles_after;
            let mut store = ComAmazonawsConfigserviceStarlingdoveserviceState::default();
            store
                .config_rules
                .insert(ACCOUNT_RULE.to_string(), account_wide_rule(invoked_at));

            // The pass this row runs, over the account's own configuration.
            let pass_at = invoked_at + elapsed;
            let account = observed_account_without_a_password_policy();
            let changes = store.evaluate_rules(Some(&account), pass_at);
            let published: Vec<String> = changes
                .iter()
                .map(|change| change.new_result.compliance_type.clone())
                .collect();
            let placed: Vec<String> = store.config_rules[ACCOUNT_RULE]
                .evaluation_results
                .values()
                .map(|result| result.compliance_type.clone())
                .collect();
            let expected: Vec<String> = if evaluated {
                vec![COMPLIANCE_TYPE_NON_COMPLIANT.to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(
                (&placed, &published),
                (&expected, &expected),
                "case {case:?}: expected the pass to record and report {expected:?}, got \
                 {placed:?} recorded and {published:?} reported"
            );

            // Whether a FURTHER pass is owed, asked the way the pump asks it: at an
            // instant well past the one the rule's own pass completes at, which is where
            // a pass that reached the rule too early must still leave one owed.
            let asked_at = pass_at + Duration::from_secs(1);
            store.recording_pass_due = None;
            store.owe_recording_pass(asked_at);
            assert_eq!(
                store.recording_pass_due,
                (!evaluated).then_some(asked_at + RECORDING_PASS_DUE_AFTER),
                "case {case:?}: expected a further pass to be owed: {}, got {:?}",
                !evaluated,
                store.recording_pass_due
            );
        }
    }

    /// A store whose customer managed configuration recorder is RECORDING with the
    /// recording group `group`, which is the state a start leaves behind.
    fn recording_store(
        group: Option<crate::ops::types::RecordingGroup>,
    ) -> ComAmazonawsConfigserviceStarlingdoveserviceState {
        const RECORDER: &str = "the-recorder";
        let mut store = ComAmazonawsConfigserviceStarlingdoveserviceState::default();
        store.recorders.insert(
            RECORDER.to_string(),
            crate::state::RecorderEntry {
                name: RECORDER.to_string(),
                recording_group: group,
                ..crate::state::RecorderEntry::default()
            },
        );
        store.recorder_status.insert(
            RECORDER.to_string(),
            crate::state::RecorderStatusEntry {
                name: RECORDER.to_string(),
                recording: true,
                ..crate::state::RecorderStatusEntry::default()
            },
        );
        store
    }

    /// A recording group that records the resource types `types` NAMES and nothing else.
    fn group_of(types: &[&str]) -> crate::ops::types::RecordingGroup {
        crate::ops::types::RecordingGroup {
            all_supported: false,
            resource_types: Some(types.iter().map(ToString::to_string).collect()),
            ..crate::ops::types::RecordingGroup::default()
        }
    }

    /// The INVENTORY a configuration recorder owes once it begins recording is ONE pass
    /// over every type it records — what the account holds, as one picture — and it is the
    /// recorder's own clock that takes it, not the call that started it. Every pass after
    /// that one takes a single type in turn and the types come round again, so no pass past
    /// the inventory does the whole account's work.
    ///
    /// The rows differ along the recording group the recorder records with: one recording
    /// every supported type, and one naming a single type.
    #[test]
    fn the_inventory_pass_takes_every_recorded_type_and_every_later_pass_one_in_turn() {
        let cases: [(&str, Option<crate::ops::types::RecordingGroup>); 2] = [
            ("a recorder recording every supported type", None),
            (
                "a recorder recording one named type",
                Some(group_of(&[SQS_QUEUE_RESOURCE_TYPE])),
            ),
        ];
        let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        for (case, group) in cases {
            let mut store = recording_store(group);
            let recorded = store.recorded_resource_types();
            assert!(
                !recorded.is_empty(),
                "case {case:?}: expected the recorder to record at least one observable \
                 type, got {recorded:?}"
            );

            // The start owes the inventory and the pass that performs it; nothing is taken
            // before the clock makes that pass due.
            store.owe_recording_inventory();
            store.owe_recording_pass(started_at);
            assert_eq!(
                store.take_due_recording_pass(started_at),
                None,
                "case {case:?}: expected no pass to be due at the instant the recorder \
                 started"
            );

            let mut at = started_at + RECORDING_PASS_DUE_AFTER;
            assert_eq!(
                store.take_due_recording_pass(at).as_deref(),
                Some(recorded.as_slice()),
                "case {case:?}: expected the inventory pass to observe every recorded type"
            );

            // Every pass after the inventory: one type, in turn, coming round again — which
            // the second lap through the recorded types is what shows.
            for expected in recorded.iter().chain(recorded.iter()) {
                store.note_recording_pass_performed(at);
                at += RECORDING_PASS_DUE_AFTER;
                assert_eq!(
                    store.take_due_recording_pass(at).as_deref(),
                    Some([*expected].as_slice()),
                    "case {case:?}: expected the pass after the inventory to observe one \
                     type in turn, {expected:?}"
                );
            }
        }
    }
}
