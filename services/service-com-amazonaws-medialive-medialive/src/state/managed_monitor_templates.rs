// SPDX-License-Identifier: CC0-1.0

//! The AWS-PROVIDED monitor template catalog: the cloudwatch alarm template
//! GROUPS the service itself publishes and the TEMPLATES inside them.
//!
//! One file for the whole catalog — the seed rows, the ids and ARNs they are
//! published under, the instant they were published and the records a region's
//! store is seeded with — so the catalog can be read, and merged, on its own,
//! exactly as the [`super::offerings`] catalog beside it is.
//!
//! ## Why this is state and not a response a handler assembles
//!
//! `CloudWatchAlarmTemplateGroupSummary$Id` is "A cloudwatch alarm template
//! group's id. AWS provided template groups have ids that start with `aws-`" and
//! `CloudWatchAlarmTemplateSummary$Id` says the same of a template, so the model
//! itself records that this resource family has two provenances: the ones an
//! account creates and the ones the SERVICE publishes. The published ones exist
//! in every account without anybody creating them — there is no operation that
//! creates one — so they are seeded into each region's partition when it comes
//! up ([`super::ComAmazonawsMedialiveMedialiveState::with_mints`]) and every
//! reader (the listings, the single gets, the `Scope` filter, a group's
//! `TemplateCount`) answers from that one store rather than from a catalog of its
//! own.
//!
//! Because they belong to the service and not to the account, they are READ
//! ONLY: nothing writes a seeded record after the partition is built, and the
//! operations that modify or delete a monitor template resource refuse one whose
//! id carries the AWS-provided prefix ([`is_published_id`]). An account's own
//! template may be
//! created INSIDE a published group — that is the documented starting point for
//! MediaLive monitoring — which is why a published group's `TemplateCount` is
//! still derived from the templates that exist rather than from this table.
//!
//! ## Where the data comes from
//!
//! * The GROUP NAMES are the catalog's own: these are the groups MediaLive
//!   publishes, one per media workflow it ships monitoring for, and a client
//!   resolves a published group by exactly these names.
//! * A published TEMPLATE's NAME is the name the catalog publishes that alarm
//!   under, which is DERIVED rather than stored: the `AWS-` prefix, the metric
//!   the alarm watches followed by the direction a breach of it lies in, then
//!   the workflow family of the group publishing it
//!   (`AWS-<Metric><High|Low>-<Workflow>Workflows`, see
//!   [`PublishedTemplate::name`]). A client resolves a published template by
//!   that name as readily as by its id (`Identifier`: "Can be either be its id
//!   or current name"), so the form matters as much as the id's does.
//! * A template's `MetricName` is a metric the service named by its
//!   `TargetResourceType` publishes to CloudWatch, which is what
//!   `MetricName` requires ("Must be compatible with targetResourceType").
//! * The ids are the CATALOG's: a published resource is published under the id
//!   the service assigns it, in the `aws-` form the `Id` member documents, and
//!   that id is carried with the entry rather than computed from where the entry
//!   sits in this table (see [`PublishedGroup::id`] and
//!   [`PublishedTemplate::id`]), so it keeps naming the same published resource
//!   when the catalog gains or loses an entry elsewhere. Every id below is one
//!   the service publishes a resource of this catalog under — the published id
//!   SET is the catalog's, as the recordings of it report it, so no id this
//!   emulator invented is served beside them. WHICH published id names which of
//!   the template rows is disclosed only for the rows the recordings identify;
//!   for the rest the published ids are paired with the rows in the order this
//!   table lists them, because no recording discloses that pairing.
//! * The alarm settings (period, evaluation periods, datapoints, threshold,
//!   missing-data treatment) and the prose of a template's `Description` are
//!   likewise CHOSEN, as the [`super::offerings`] catalog's prices are: no AWS
//!   document gives them machine-readably. Each is a pure function of the row, so
//!   two reads of one published template report the same settings, but nothing
//!   should read them as AWS's published alarm thresholds.
//! * `CreatedAt`/`ModifiedAt` are the instant the catalog publishes THAT ENTRY
//!   at ([`PublishedGroup::published_at_millis`]) rather than the instant the
//!   store came up: a published catalog's timestamps are a property of the
//!   catalog, so they are the same on every call, in every region and on every
//!   run, and what a caller caches about one entry stays true — and they are
//!   carried per published group rather than shared by the whole catalog, so a
//!   client that sorts or filters the catalog by `CreatedAt` reads the groups
//!   apart instead of seeing one bucket.
//! * The NUMBER of templates each group publishes is the catalog's own, as the
//!   recordings of this catalog report it in that group's `TemplateCount`: the
//!   rows below give each published group that many templates, so
//!   `TemplateCount` — which is derived from the templates that exist, never
//!   stored — reports the catalog's count and a client that pages
//!   `ListCloudWatchAlarmTemplates` by it reads every template in the group.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use super::{CloudWatchAlarmTemplateGroupRecord, CloudWatchAlarmTemplateRecord};

/// A published instant, in milliseconds since the Unix epoch, as a
/// [`SystemTime`].
///
/// Milliseconds rather than seconds because `__timestampIso8601` carries
/// `@timestampFormat("date-time")`, which reports an instant to sub-second
/// precision, and a published instant is reported exactly as the catalog holds
/// it.
fn published_at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The ARN of a published monitor template resource in `region`.
///
/// A published resource belongs to the SERVICE rather than to an account, so the
/// ARN's account-id field is EMPTY — which is what tells a client that the
/// resource it names is AWS-provided and not one of its own — while the region
/// field names the regional endpoint the resource is read through. An
/// account-owned resource of the same family keeps the account-bearing form
/// `::engine::emulator_arn` builds.
pub fn service_owned_arn(region: &str, resource: &str) -> String {
    format!("arn:aws:medialive:{region}::{resource}")
}

/// The prefix every published id carries, as the `Id` members document it
/// ("AWS provided template groups have ids that start with `aws-`").
const PUBLISHED_ID_PREFIX: &str = super::template_scope::AWS_PROVIDED_ID_PREFIX;

/// Whether `id` names a resource of this published catalog rather than one the
/// account created.
pub fn is_published_id(id: &str) -> bool {
    id.starts_with(PUBLISHED_ID_PREFIX)
}

/// What a listing of a monitor template resource reports, in two parts: the
/// catalog the SERVICE publishes and the resources the ACCOUNT created.
///
/// The parts are separate because only ONE of them is the collection a page is
/// cut from. The catalog is not a collection of the account's at all — it is the
/// same in every account and every region, no caller can add to it or remove
/// from it, and nothing identifies a place in it that a caller could resume at —
/// so a response reports it in full beside the page it serves, which is what a
/// recorded listing shows: a request whose `MaxResults` was smaller than the
/// catalog was answered with every published group AND the group the account had
/// just created, in one response. `MaxResults` and `NextToken` therefore walk the
/// account's own resources, and the published catalog travels with the page that
/// starts a fresh walk.
#[derive(Debug)]
pub struct ListingParts<'a, R> {
    /// The resources the SERVICE publishes, in id order — in full on a request
    /// that starts a fresh walk, and EMPTY on a continuation, so a client paging
    /// the listing is handed each published resource exactly once.
    pub published: Vec<&'a R>,
    /// The resources the ACCOUNT created, in id order, from the resume point a
    /// `NextToken` named — the collection a page is cut from.
    pub account: Vec<&'a R>,
}

/// Split the monitor template resources of one kind into the two parts a listing
/// reports ([`ListingParts`]), each in id order, resuming the account's own at
/// the resource `start` names when a `NextToken` carried a resume point.
///
/// One reading for every listing of this family (the alarm template groups and
/// the alarm templates inside them), so neither can drift into a page rule or an
/// order of its own.
///
/// Each part is ordered by the id ALONE, which is what a `NextToken` carries, so
/// a token whose resource was deleted since the previous page still names the
/// place to resume at: the scan simply continues at the next surviving id. A
/// request still narrows what it is reported by `Scope` ([`template_scope`]),
/// which is applied to both parts by the caller.
pub fn listing_parts<'a, R, F>(
    records: impl Iterator<Item = &'a R>,
    id: F,
    start: Option<&'a str>,
) -> ListingParts<'a, R>
where
    R: 'a,
    F: Fn(&'a R) -> &'a str + Copy + 'a,
{
    let mut published: Vec<&'a R> = Vec::new();
    let mut account: Vec<&'a R> = Vec::new();
    for record in records {
        if is_published_id(id(record)) {
            if start.is_none() {
                published.push(record);
            }
        } else if start.is_none_or(|first| id(record) >= first) {
            account.push(record);
        }
    }
    published.sort_by_key(|record| id(record));
    account.sort_by_key(|record| id(record));
    ListingParts { published, account }
}

/// Why a write to a monitor template resource changed nothing.
///
/// The two refusals every write of this family shares: nothing in the request's
/// region answers to the identifier, or the resource it names is one the SERVICE
/// publishes — which this account reads like any other and may not write.
#[derive(Debug)]
pub enum PublishedWriteRefusal {
    /// No resource of that type in the request's region answers to the
    /// identifier, by either form `Identifier` documents (its id or its current
    /// name).
    NotFound,
    /// The identifier names a resource of the published catalog.
    Published,
}

/// The message a write refused because its subject is one the service publishes
/// carries: the resource type, the identifier the request named, then that it is
/// AWS-provided and not the account's to change.
///
/// ONE builder, so no two of the operations that write a monitor template
/// resource word that refusal two ways; the identifier comes from the request,
/// so the message says what the caller must change. The FIXED text is this
/// emulator's own and UNVERIFIED against the real service: no recording of a
/// write to an AWS-provided monitor template resource is available to take the
/// sentence from, so it states the rule plainly rather than guessing at a
/// wording.
pub fn published_resource_message(resource_type: &str, identifier: &str) -> String {
    format!("{resource_type} {identifier} is provided by AWS and cannot be modified")
}

/// One published alarm template, before it becomes a
/// [`CloudWatchAlarmTemplateRecord`].
#[derive(Debug, Clone, Copy)]
pub struct PublishedTemplate {
    /// The `Id` the service publishes this template under, in the `aws-` form
    /// the `Id` member documents for a published resource ("AWS provided
    /// templates have ids that start with `aws-`") — the prefix and seven
    /// digits, which is all `__stringMin7Max11PatternAws097` admits.
    ///
    /// Carried with the ROW, exactly as a published group's id is, and never
    /// computed from where the row sits in [`CATALOG`]: a published id is opaque
    /// data the service assigns to that one entry, which a client pins a
    /// template by (an alarm set attached to a signal map, infrastructure that
    /// records the ARN built from it), so it has to keep naming the same
    /// published template when the catalog gains or loses an entry elsewhere.
    /// Every id in the table is one the service publishes a template of this
    /// catalog under; which published id names which row is the recordings'
    /// where they identify a row and this table's pairing for the rest (see the
    /// module docs).
    pub id: &'static str,
    /// The `CloudWatchAlarmTemplateTargetResourceType` the template generates
    /// alarms for, spelled as the model declares it.
    pub target_resource_type: &'static str,
    /// A metric the service that owns [`Self::target_resource_type`] publishes
    /// to CloudWatch.
    pub metric_name: &'static str,
    /// The `CloudWatchAlarmTemplateComparisonOperator`.
    pub comparison_operator: &'static str,
    /// The `CloudWatchAlarmTemplateStatistic`.
    pub statistic: &'static str,
    /// `Period`, in seconds, inside `__integerMin10Max86400`.
    pub period: i32,
    /// `EvaluationPeriods`, the N of the alarm's "M out of N".
    pub evaluation_periods: i32,
    /// `DatapointsToAlarm`, its M.
    pub datapoints_to_alarm: i32,
    pub threshold: f64,
    /// The `CloudWatchAlarmTemplateTreatMissingData`.
    pub treat_missing_data: &'static str,
}

/// One published template group, before it becomes a
/// [`CloudWatchAlarmTemplateGroupRecord`].
#[derive(Debug, Clone, Copy)]
pub struct PublishedGroup {
    /// The `Id` the service publishes the group under, in the `aws-` form the
    /// `Id` member documents for a published resource ("AWS provided template
    /// groups have ids that start with `aws-`") — the prefix and seven digits,
    /// which is all `__stringMin7Max11PatternAws097` admits.
    ///
    /// The id is the CATALOG's, not a counter of this emulator's: a client pins
    /// a published group by it (a signal map association, a template created
    /// inside a published group, infrastructure that records the ARN built from
    /// it), so it has to be the id that names this group on the service, and it
    /// is therefore the same in every region, for every account and in every
    /// process. The pairs below are the published id of each published group, as
    /// the recordings of this catalog report them — the service assigns the
    /// digits, and nothing derives them from the group's position or name.
    pub id: &'static str,
    /// The group's `Name`, as the service publishes it.
    pub name: &'static str,
    /// The instant the catalog publishes THIS group at — what the group and the
    /// templates inside it report as their `CreatedAt` and `ModifiedAt` — in
    /// milliseconds since the Unix epoch.
    ///
    /// Carried per group rather than once for the catalog, and written as the
    /// absolute instant it is rather than as a distance from another group's:
    /// each published group was published at its own instant, so each reports
    /// its own, and a client that orders or filters the catalog by `CreatedAt`
    /// tells the groups apart. The instants the recordings of this catalog
    /// disclose are those groups' published instants; the rest are CHOSEN, as
    /// this catalog's alarm settings are — no recording discloses them — each a
    /// fixed instant inside the publication window the disclosed ones evidence,
    /// which spans the months the catalog was published over rather than one
    /// minute, and no two groups share one.
    pub published_at_millis: u64,
    pub templates: &'static [PublishedTemplate],
}

/// The prefix every published monitor template resource's `Name` carries, the
/// one the published group names themselves are published under.
const PUBLISHED_NAME_PREFIX: &str = "AWS-";

/// The workflow family a published group covers, as a published name spells it:
/// the group's own `Name` without the prefix every published name carries
/// (`AWS-MediaLiveUdpAndRtmpWorkflows` -> `MediaLiveUdpAndRtmpWorkflows`).
fn workflow_family(group_name: &str) -> &str {
    group_name
        .strip_prefix(PUBLISHED_NAME_PREFIX)
        .unwrap_or(group_name)
}

/// Which side of the threshold a breach of an alarm built from this template
/// lies on, as a published template's name spells it: a comparison that trips
/// when the statistic rises above the threshold alarms on a HIGH metric, and one
/// that trips when it falls under the threshold on a LOW one.
fn breach_direction(comparison_operator: &str) -> &'static str {
    match comparison_operator {
        comparison_operator::LESS_THAN | comparison_operator::LESS_THAN_OR_EQUAL_TO => "Low",
        // `GreaterThanThreshold`, `GreaterThanOrEqualToThreshold`, and anything
        // a later model adds.
        _ => "High",
    }
}

impl PublishedTemplate {
    /// The name the published template carries: the metric the alarm watches and
    /// the direction a breach of it lies in, then the workflow family of the
    /// group that publishes it, under the prefix every published monitor
    /// resource's name carries.
    ///
    /// DERIVED from the row and its group, so no two rows of this table can
    /// collide on a name and a published name cannot drift from the alarm it
    /// names. Both components are the catalog's own vocabulary: the metric is
    /// the one the alarm is evaluated on and the family is the publishing
    /// group's `Name`, which is what keeps every published template's `Name`
    /// unique in the region (`Name`: "Names must be unique within the scope of a
    /// resource type in a specific region").
    fn name(&self, group_name: &str) -> String {
        format!(
            "{PUBLISHED_NAME_PREFIX}{metric}{direction}-{family}",
            metric = self.metric_name,
            direction = breach_direction(self.comparison_operator),
            family = workflow_family(group_name),
        )
    }

    /// The sentence this template's `Description` carries: what the alarm trips
    /// on, read out of the row's own settings.
    ///
    /// The emulator's own prose (see the module docs), derived rather than
    /// stored, so it cannot drift from the settings beside it.
    fn description(&self) -> String {
        format!(
            "Alarms when the {statistic} of {metric} is {sense} {threshold} \
             for {datapoints} of {evaluation_periods} periods of {period} seconds.",
            statistic = self.statistic,
            metric = self.metric_name,
            sense = comparison_sense(self.comparison_operator),
            threshold = self.threshold,
            datapoints = self.datapoints_to_alarm,
            evaluation_periods = self.evaluation_periods,
            period = self.period,
        )
    }
}

/// How a comparison operator reads in a description: which side of the threshold
/// the breaching statistic is on, and whether the threshold itself breaches.
fn comparison_sense(comparison_operator: &str) -> &'static str {
    match comparison_operator {
        comparison_operator::GREATER_THAN_OR_EQUAL_TO => "at or above",
        comparison_operator::LESS_THAN => "below",
        comparison_operator::LESS_THAN_OR_EQUAL_TO => "at or below",
        // `GreaterThanThreshold`, and anything a later model adds.
        _ => "above",
    }
}

/// The `CloudWatchAlarmTemplateComparisonOperator` values this catalog names,
/// spelled exactly as the model declares them (`smithy_query(query="shape",
/// shape="CloudWatchAlarmTemplateComparisonOperator")`).
pub mod comparison_operator {
    pub const GREATER_THAN: &str = "GreaterThanThreshold";
    pub const GREATER_THAN_OR_EQUAL_TO: &str = "GreaterThanOrEqualToThreshold";
    pub const LESS_THAN: &str = "LessThanThreshold";
    pub const LESS_THAN_OR_EQUAL_TO: &str = "LessThanOrEqualToThreshold";
}

/// The `CloudWatchAlarmTemplateStatistic` values this catalog names
/// (`smithy_query(query="shape", shape="CloudWatchAlarmTemplateStatistic")`).
pub mod statistic {
    pub const AVERAGE: &str = "Average";
    pub const MAXIMUM: &str = "Maximum";
    pub const MINIMUM: &str = "Minimum";
    pub const SUM: &str = "Sum";
}

/// The `CloudWatchAlarmTemplateTreatMissingData` values this catalog names
/// (`smithy_query(query="shape",
/// shape="CloudWatchAlarmTemplateTreatMissingData")`).
pub mod treat_missing_data {
    pub const BREACHING: &str = "breaching";
    pub const MISSING: &str = "missing";
    pub const NOT_BREACHING: &str = "notBreaching";
}

/// The `CloudWatchAlarmTemplateTargetResourceType` values this catalog names
/// (`smithy_query(query="shape",
/// shape="CloudWatchAlarmTemplateTargetResourceType")`).
pub mod target_resource_type {
    pub const CLOUDFRONT_DISTRIBUTION: &str = "CLOUDFRONT_DISTRIBUTION";
    pub const MEDIACONNECT_FLOW: &str = "MEDIACONNECT_FLOW";
    pub const MEDIALIVE_CHANNEL: &str = "MEDIALIVE_CHANNEL";
    pub const MEDIALIVE_MULTIPLEX: &str = "MEDIALIVE_MULTIPLEX";
    pub const MEDIAPACKAGE_CHANNEL: &str = "MEDIAPACKAGE_CHANNEL";
    pub const MEDIAPACKAGE_ORIGIN_ENDPOINT: &str = "MEDIAPACKAGE_ORIGIN_ENDPOINT";
    pub const MEDIATAILOR_PLAYBACK_CONFIGURATION: &str = "MEDIATAILOR_PLAYBACK_CONFIGURATION";
}

/// The published catalog, written in the order the groups' names sort in.
///
/// The TABLE's order is the table's own: a listing reports the resources of a
/// kind in id order ([`in_listing_order`]), which is the order a `NextToken`
/// resumes a page at, so where a row sits here changes nothing a caller sees.
///
/// The set is the same in every region and for every account: this is what the
/// service publishes, not what a caller created.
///
/// Each group holds as many templates as the catalog publishes in it, which is
/// what its `TemplateCount` reports ("The number of templates in a group",
/// derived from the templates that exist): the COUNT is the catalog's, as the
/// recordings of this catalog report it, while which metric each of those
/// templates watches is chosen as the module docs state.
pub const CATALOG: &[PublishedGroup] = &[
    PublishedGroup {
        id: "aws-1160891",
        name: "AWS-CloudFrontGeneralWorkflows",
        // 2024-04-09T16:15:25.342Z, the instant the recordings of this catalog
        // report this group's `createdAt` as.
        published_at_millis: 1_712_679_325_342,
        templates: &[
            PublishedTemplate {
                id: "aws-0799931",
                target_resource_type: target_resource_type::CLOUDFRONT_DISTRIBUTION,
                metric_name: "4xxErrorRate",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 5.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-0977191",
                target_resource_type: target_resource_type::CLOUDFRONT_DISTRIBUTION,
                metric_name: "5xxErrorRate",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-4336130",
        name: "AWS-MediaConnectArqProtocolWorkflows",
        published_at_millis: 1_724_173_552_311,
        templates: &[
            PublishedTemplate {
                id: "aws-1006000",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceNotRecoveredPackets",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-1122228",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceRoundTripTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 200.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-1407899",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceDisconnects",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-1498844",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourcePacketLossPercent",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.01,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-1535630",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceConnected",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 2,
                datapoints_to_alarm: 2,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-2587288",
        name: "AWS-MediaConnectCdiJpegxsWorkflows",
        published_at_millis: 1_727_884_099_620,
        templates: &[
            PublishedTemplate {
                id: "aws-1914959",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourcePacketLossPercent",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.01,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-2065749",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceConnected",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 2,
                datapoints_to_alarm: 2,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-2548612",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceBitRate",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-5128237",
        name: "AWS-MediaConnectInputFailoverWorkflows",
        published_at_millis: 1_731_611_578_443,
        templates: &[
            PublishedTemplate {
                id: "aws-2603472",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "FailoverSwitches",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-2623530",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceConnected",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 2,
                datapoints_to_alarm: 2,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-2852626",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourcePacketLossPercent",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.01,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-3173427",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceNotRecoveredPackets",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-3578102",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceBitRate",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-4123215",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceDisconnects",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-3414886",
        name: "AWS-MediaConnectRtpWorkflows",
        published_at_millis: 1_724_173_594_078,
        templates: &[
            PublishedTemplate {
                id: "aws-4376304",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceNotRecoveredPackets",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-4522757",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceTSSyncLoss",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-4586609",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourceContinuityCounter",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-4643724",
                target_resource_type: target_resource_type::MEDIACONNECT_FLOW,
                metric_name: "SourcePacketLossPercent",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.01,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-4237617",
        name: "AWS-MediaLiveMultiplexWorkflows",
        published_at_millis: 1_736_268_011_236,
        templates: &[
            PublishedTemplate {
                id: "aws-4769925",
                target_resource_type: target_resource_type::MEDIALIVE_MULTIPLEX,
                metric_name: "ActiveAlerts",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-5164293",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "ChannelInputErrorSeconds",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-5351038",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "InputLossSeconds",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-5358904",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "DroppedFrames",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-5828488",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "FillMsec",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-5842505",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "PrimaryInputActive",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-5871361",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "InputVideoFrameRate",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 20.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-6210853",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "SvqTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-5775786",
        name: "AWS-MediaLiveToMediaPackageWorkflows",
        published_at_millis: 1_712_679_281_905,
        templates: &[
            PublishedTemplate {
                id: "aws-6316420",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "Output4xxErrors",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-6394869",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "Output5xxErrors",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-6438270",
                target_resource_type: target_resource_type::MEDIAPACKAGE_CHANNEL,
                metric_name: "IngressResponseTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-6655792",
                target_resource_type: target_resource_type::MEDIAPACKAGE_ORIGIN_ENDPOINT,
                metric_name: "EgressResponseTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            // One of the two published templates a recording of the catalog
            // identifies: its published id, and the metric, period and statistic
            // it reports, are carried as that recording reports them.
            PublishedTemplate {
                id: "aws-0563153",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "InputLossSeconds",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-6720654",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "ActiveAlerts",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-6726660",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "DroppedFrames",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-7115036",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "FillMsec",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-7179797",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "PrimaryInputActive",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-7398438",
                target_resource_type: target_resource_type::MEDIAPACKAGE_CHANNEL,
                metric_name: "IngressRequestCount",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-7458327",
                target_resource_type: target_resource_type::MEDIAPACKAGE_ORIGIN_ENDPOINT,
                metric_name: "EgressRequestCount",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-1484347",
        name: "AWS-MediaLiveUdpAndRtmpWorkflows",
        // 2024-04-09T16:13:16.138Z, the instant the recordings of this catalog
        // report this group's `createdAt` as.
        published_at_millis: 1_712_679_196_138,
        templates: &[
            PublishedTemplate {
                id: "aws-7475089",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "ActiveAlerts",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-7592420",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "InputVideoFrameRate",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 20.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-8052261",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "FillMsec",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-8216560",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "DroppedFrames",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            // One of the two published templates a recording of the catalog
            // identifies: its published id and every setting that recording
            // reports are carried as it reports them.
            PublishedTemplate {
                id: "aws-0253256",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "ChannelInputErrorSeconds",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::MAXIMUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::MISSING,
            },
            PublishedTemplate {
                id: "aws-8435748",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "InputLossSeconds",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 60,
                evaluation_periods: 1,
                datapoints_to_alarm: 1,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-8530236",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "PrimaryInputActive",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::MINIMUM,
                period: 60,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::BREACHING,
            },
            PublishedTemplate {
                id: "aws-8557488",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "SvqTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-8618074",
                target_resource_type: target_resource_type::MEDIALIVE_CHANNEL,
                metric_name: "NetworkOut",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-2520023",
        name: "AWS-MediaPackageGeneralWorkflows",
        published_at_millis: 1_718_115_727_864,
        templates: &[
            PublishedTemplate {
                id: "aws-8755167",
                target_resource_type: target_resource_type::MEDIAPACKAGE_CHANNEL,
                metric_name: "IngressResponseTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-8905682",
                target_resource_type: target_resource_type::MEDIAPACKAGE_ORIGIN_ENDPOINT,
                metric_name: "EgressRequestCount",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 3,
                threshold: 1.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-9195932",
                target_resource_type: target_resource_type::MEDIAPACKAGE_ORIGIN_ENDPOINT,
                metric_name: "EgressResponseTime",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 1000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
    PublishedGroup {
        id: "aws-3840949",
        name: "AWS-MediaTailorAdInsertionWorkflows",
        // 2025-02-18T18:31:29.397Z, the instant the recordings of this catalog
        // report this group's `createdAt` as — months after the first groups
        // above, which is what shows the catalog was published incrementally.
        published_at_millis: 1_739_903_489_397,
        templates: &[
            PublishedTemplate {
                id: "aws-9344639",
                target_resource_type: target_resource_type::MEDIATAILOR_PLAYBACK_CONFIGURATION,
                metric_name: "AdDecisionServer.Errors",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-9554463",
                target_resource_type: target_resource_type::MEDIATAILOR_PLAYBACK_CONFIGURATION,
                metric_name: "AdDecisionServer.Timeouts",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-9694253",
                target_resource_type: target_resource_type::MEDIATAILOR_PLAYBACK_CONFIGURATION,
                metric_name: "Avail.FillRate",
                comparison_operator: comparison_operator::LESS_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.9,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-9829119",
                target_resource_type: target_resource_type::MEDIATAILOR_PLAYBACK_CONFIGURATION,
                metric_name: "Origin.Errors",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::SUM,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 0.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
            PublishedTemplate {
                id: "aws-9936566",
                target_resource_type: target_resource_type::MEDIATAILOR_PLAYBACK_CONFIGURATION,
                metric_name: "AdDecisionServer.Latency",
                comparison_operator: comparison_operator::GREATER_THAN,
                statistic: statistic::AVERAGE,
                period: 300,
                evaluation_periods: 3,
                datapoints_to_alarm: 2,
                threshold: 2000.0,
                treat_missing_data: treat_missing_data::NOT_BREACHING,
            },
        ],
    },
];

/// The published groups of `region`, as the records a region's partition is
/// seeded with: one per row of [`CATALOG`], in catalog order, each carrying the
/// instant the catalog publishes it at.
///
/// `Description` is absent: the catalog publishes a group under its name, and
/// nothing derives a description for one.
pub fn published_groups(region: &str) -> Vec<CloudWatchAlarmTemplateGroupRecord> {
    CATALOG
        .iter()
        .map(|group| {
            let id = group.id.to_string();
            let published = published_at(group.published_at_millis);
            CloudWatchAlarmTemplateGroupRecord {
                arn: service_owned_arn(region, &format!("cloudwatch-alarm-template-group:{id}")),
                id,
                region: region.to_string(),
                name: group.name.to_string(),
                description: None,
                tags: HashMap::new(),
                created_at: published,
                modified_at: published,
            }
        })
        .collect()
}

/// The published templates of `region`, as the records a region's partition is
/// seeded with: the templates of each catalog group, in catalog order, each
/// carrying the id of the group that publishes it and the instant that group is
/// published at — a template is published with its group, so the two report one
/// instant.
pub fn published_templates(region: &str) -> Vec<CloudWatchAlarmTemplateRecord> {
    let mut templates = Vec::new();
    for group in CATALOG {
        let published = published_at(group.published_at_millis);
        for template in group.templates {
            let id = template.id.to_string();
            templates.push(CloudWatchAlarmTemplateRecord {
                arn: service_owned_arn(region, &format!("cloudwatch-alarm-template:{id}")),
                id,
                region: region.to_string(),
                group_id: group.id.to_string(),
                name: template.name(group.name),
                description: Some(template.description()),
                comparison_operator: template.comparison_operator.to_string(),
                datapoints_to_alarm: Some(template.datapoints_to_alarm),
                evaluation_periods: template.evaluation_periods,
                metric_name: template.metric_name.to_string(),
                period: template.period,
                statistic: template.statistic.to_string(),
                target_resource_type: template.target_resource_type.to_string(),
                threshold: template.threshold,
                treat_missing_data: template.treat_missing_data.to_string(),
                tags: HashMap::new(),
                created_at: published,
                modified_at: published,
            });
        }
    }
    templates
}
