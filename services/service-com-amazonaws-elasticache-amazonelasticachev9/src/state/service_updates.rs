// SPDX-License-Identifier: CC0-1.0

use super::*;

/// `ServiceUpdateStatus`'s values (`smithy_query(query="shape",
/// shape="ServiceUpdateStatus")`: `available | cancelled | expired`). A filter
/// naming anything else is refused by the boundary validator before a handler
/// runs, because the member is a modelled enum.
pub const SERVICE_UPDATE_AVAILABLE: &str = "available";
/// See [`SERVICE_UPDATE_AVAILABLE`].
pub const SERVICE_UPDATE_CANCELLED: &str = "cancelled";
/// See [`SERVICE_UPDATE_AVAILABLE`].
pub const SERVICE_UPDATE_EXPIRED: &str = "expired";

/// The only value `ServiceUpdateType` declares
/// (`smithy_query(query="shape", shape="ServiceUpdateType")`:
/// `security-update`).
pub const SERVICE_UPDATE_TYPE: &str = "security-update";

/// The type an END-OF-LIFE update carries: the update that asks for an engine
/// major version to be left before it stops being served.
///
/// `ServiceUpdateType`'s enum lists only [`SERVICE_UPDATE_TYPE`], while
/// ElastiCache publishes this second type beside it; `ServiceUpdate$Type` is a
/// plain string on the wire, so an update reports the type of its own kind
/// rather than the one value the enum lists.
pub const SERVICE_UPDATE_TYPE_ENGINE_MAJOR_VERSION: &str = "engine-major-version-update";

/// The type an ENGINE PATCH update carries: the update that carries the nodes a
/// resource runs onto the engines' latest patch release, without changing the
/// engine version the resource is configured with.
///
/// As with [`SERVICE_UPDATE_TYPE_ENGINE_MAJOR_VERSION`], `ServiceUpdateType`'s
/// enum lists only [`SERVICE_UPDATE_TYPE`] while ElastiCache publishes this type
/// beside it, and `ServiceUpdate$ServiceUpdateType` is a plain string on the
/// wire, so an update reports the type of its own kind.
pub const SERVICE_UPDATE_TYPE_ENGINE_PATCH: &str = "engine-update";

/// How `ServiceUpdate$Engine` names the engines one update applies to when it
/// applies to SEVERAL: "the Elasticache engine to which the update applies" is
/// one string, so an update released for more than one engine names them all in
/// it, separated by this.
pub const ENGINE_LIST_SEPARATOR: &str = ", ";

/// The `EstimatedUpdateTime` a SECURITY update carries: "The estimated length
/// of time the service update will take".
///
/// A service update is applied node by node, whatever its kind — a security
/// update replaces the engine binary a node runs and the next node follows — so
/// the published estimate is stated PER NODE rather than as one figure for the
/// resource, however many nodes it has, the way the estimate of every published
/// update is (see [`SERVICE_UPDATE_ESTIMATED_TIME_PER_NODE`]).
pub const SERVICE_UPDATE_ESTIMATED_TIME: &str = "15 minutes per node";

/// The `EstimatedUpdateTime` an engine MAJOR-VERSION update carries.
///
/// A major-version upgrade is applied node by node, so the published estimate is
/// stated per node rather than as one figure for the resource, however many
/// nodes it has.
pub const SERVICE_UPDATE_ESTIMATED_TIME_PER_NODE: &str = "30 minutes per node";

/// The instant the published catalog date `stamp` names.
///
/// Every date in this catalog is written as the RFC-3339 instant AWS reports it
/// as (`ServiceUpdateReleaseDate` and its siblings are `TStamp` members), and
/// read through the same timestamp implementation the rest of the service
/// serialises them with. A literal in this module that is not an instant is a
/// defect in the module, not anything a request can ask for, which is why it
/// panics rather than resolving to some other date.
fn published_date(stamp: &str) -> SystemTime {
    let parsed = ::aws_smithy_types::DateTime::from_str(
        stamp,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("the published date {stamp} is an RFC-3339 instant: {error}"));
    SystemTime::try_from(parsed)
        .unwrap_or_else(|_| panic!("the published date {stamp} is an instant after the epoch"))
}

/// The recommended apply-by date and the end date of the entries this catalog
/// publishes as still OPEN (`ServiceUpdateRecommendedApplyByDate`: "the
/// recommendend date to apply the service update in order to ensure
/// compliance"; `ServiceUpdateEndDate`: "the date after which the service
/// update is no longer available").
///
/// A published catalog is a fixed set of dated entries, so an entry's window is
/// stated once here rather than recomputed from the clock the store came up on.
/// These two are deliberately far out: they are the dates of the entries the
/// catalog publishes as OPEN, so those entries stay available and still ahead of
/// their recommended date — and the catalog keeps publishing both an update
/// inside its window and one the clock has carried past its end date — for as
/// long as this emulator is in service.
const CATALOG_OPEN_APPLY_BY: &str = "2039-01-01T00:00:00Z";
/// See [`CATALOG_OPEN_APPLY_BY`].
const CATALOG_OPEN_END: &str = "2040-01-01T00:00:00Z";

/// One row of the service-update catalog this emulator publishes.
///
/// AWS publishes ElastiCache service updates itself — the API has no operation
/// that creates, cancels or expires one — and neither the model nor the docs
/// name any particular update, so this table is the emulator's OWN published
/// catalog rather than a claim about what AWS has released. Every column of it,
/// the DATES and the DESCRIPTION included, is fixed by the catalog: a published
/// update is the same entry on every store this build brings up, so a client
/// that read a name, a severity, a window or a description once reads the same
/// one on the next call and on the next boot. Nothing about a row is composed
/// when it is READ either — `ServiceUpdate$ServiceUpdateDescription` ("provides
/// details of the service update") is the update's own published text, not a
/// sentence assembled from the columns beside it.
struct PublishedUpdate {
    /// The tail of this row's `ServiceUpdateName`: an update's identity is part
    /// of what the service publishes, so it is the same string on every store
    /// this build brings up. See [`published_service_updates`] for the whole
    /// name.
    slug: &'static str,
    /// One of `ServiceUpdateSeverity`'s values (`critical | important | medium |
    /// low`).
    severity: &'static str,
    /// This update's own `ServiceUpdateDescription`.
    description: &'static str,
    /// "The date when the service update is initially available."
    release_date: &'static str,
    /// "The recommendend date to apply the service update in order to ensure
    /// compliance."
    recommended_apply_by_date: &'static str,
    /// "The date after which the service update is no longer available."
    end_date: &'static str,
    /// `AutoUpdateAfterRecommendedApplyByDate`: "whether the service update
    /// will be automatically applied once the recommended apply-by date has
    /// expired".
    auto_update_after_recommended_apply_by_date: bool,
}

/// The catalog's security-update rows. Every engine gets one update per row, so
/// the set spans both the availability window a published update is inside and
/// the one it has fallen out of.
const PUBLISHED_UPDATES: [PublishedUpdate; 2] = [
    PublishedUpdate {
        slug: "security-update-001",
        severity: "critical",
        description: "Addresses a critical security issue in the cache engine. Applying this \
                      update replaces the engine binary the nodes run; it does not change the \
                      engine version the cluster is configured with.",
        release_date: "2024-02-13T00:00:00Z",
        // Past: this is the entry the catalog publishes as no longer available.
        end_date: "2024-06-12T00:00:00Z",
        recommended_apply_by_date: "2024-03-14T00:00:00Z",
        auto_update_after_recommended_apply_by_date: true,
    },
    PublishedUpdate {
        slug: "security-update-002",
        severity: "important",
        description: "Addresses an important security issue in the cache engine. Applying this \
                      update replaces the engine binary the nodes run; it does not change the \
                      engine version the cluster is configured with.",
        release_date: "2025-09-09T00:00:00Z",
        recommended_apply_by_date: CATALOG_OPEN_APPLY_BY,
        end_date: CATALOG_OPEN_END,
        auto_update_after_recommended_apply_by_date: false,
    },
];

/// The engine major versions ElastiCache publishes an END-OF-LIFE update for,
/// as `(engine, how that engine is spelled in an update's name, the engine's
/// published product label, the major version segment of the name, the engine
/// version LINE the update applies to)`.
///
/// Redis OSS 6 is the line ElastiCache has announced the end of life of; the
/// engine's name in an update's name is its published product name, which is
/// why Redis OSS carries the `-oss` of it, and the product LABEL is how the
/// update's own description names the engine. A line added here is published the
/// moment it is announced, one update per [`EOL_RESOURCE_KINDS`] entry, so the
/// catalog states each end of life once instead of once per resource kind.
const PUBLISHED_EOL_UPDATES: [(&str, &str, &str, &str, &str); 1] =
    [(DEFAULT_ENGINE, "redis-oss", "Redis OSS", "v6", "6.x")];

/// The KINDS of resource an end-of-life update is published for, as the tail of
/// its `ServiceUpdateName` and as the words its description names them by.
///
/// One update per kind, because the resources that run an engine version are
/// carried onto a later major version by different operations — a cache cluster
/// by `ModifyCacheCluster` and a replication group by `ModifyReplicationGroup` —
/// so a client applies the update that names the kind of resource it holds. The
/// description names the kind the way the published description writes it, as
/// the resource type's own name.
const EOL_RESOURCE_KINDS: [(&str, &str); 2] = [
    ("cache-clusters", "Cache Clusters"),
    ("replication-groups", "Replication Groups"),
];

/// The window an end-of-life update is published over and the severity it
/// carries.
///
/// Leaving a major version is a planned upgrade of the resources that run it
/// rather than a patch, so an end-of-life update is published well before the
/// date it is recommended to be applied by, and its window is still open — see
/// [`CATALOG_OPEN_APPLY_BY`].
const EOL_RELEASE_DATE: &str = "2025-04-15T00:00:00Z";
/// See [`EOL_RELEASE_DATE`]; one of `ServiceUpdateSeverity`'s values.
const EOL_SEVERITY: &str = "important";

// ---------------------------------------------------------------------------
// The monthly engine patch updates
//
// The bulk of what ElastiCache publishes: the engines' own patch releases are
// carried onto the nodes that run them on a MONTHLY cadence, one published
// update per calendar month, rather than only when a security issue or an end
// of life forces one.
// ---------------------------------------------------------------------------

/// The engines one published PATCH update covers, in the order
/// `ServiceUpdate$Engine` names them in.
///
/// A patch update carries a release of the engine onto the nodes that run it,
/// and Valkey and Redis OSS are patched by one release — Valkey continues that
/// code base and its version numbering — so ONE published update covers both
/// rather than one per engine. Memcached's releases are patched on their own,
/// which is why that engine is not among them; its updates are the per-engine
/// rows of [`PUBLISHED_UPDATES`].
const PATCH_UPDATE_ENGINES: [&str; 2] = [ENGINE_VALKEY, DEFAULT_ENGINE];

/// The severity a patch update carries, one of `ServiceUpdateSeverity`'s values:
/// a patch release is to be taken to stay current rather than at once, which is
/// the band below the one a security fix is published in.
const PATCH_SEVERITY: &str = "important";

/// This update's own `ServiceUpdateDescription` ("provides details of the
/// service update"): one published sentence for the kind of update it is, the
/// way each row of [`PUBLISHED_UPDATES`] carries its own.
const PATCH_DESCRIPTION: &str = "Cache engine patch update. Applying this update carries the nodes \
                                 onto the latest patch release of the engine they run; it does \
                                 not change the engine version the resource is configured with.";

/// Months from a patch update's release to its recommended apply-by date.
///
/// The catalog's own window rather than a documented duration: a patch update is
/// published for the month it is released in and is recommended to be applied
/// within the quarter that follows it.
const PATCH_APPLY_BY_MONTHS: u32 = 3;

/// Months from a patch update's release to its end date, after which it is "no
/// longer available" — by then a year of later patch updates has superseded it.
/// See [`PATCH_APPLY_BY_MONTHS`].
pub const PATCH_END_MONTHS: u32 = 12;

/// How many months of patch updates the catalog publishes, counting back from
/// the month the store comes up in.
///
/// An update past its end date stays LISTED rather than being dropped —
/// `ServiceUpdateStatus` reports it as `expired`, which is what lets a client
/// filtering by that status find one — so the catalog keeps a patch update for a
/// quarter beyond the end of the year it is offered for, and drops it after
/// that. The retention past the end date is this catalog's own: AWS states none
/// for an update it has stopped offering.
pub const PATCH_CATALOG_MONTHS: u32 = PATCH_END_MONTHS + PATCH_APPLY_BY_MONTHS;

/// The first day of the calendar month `at` falls in, or `None` for an instant
/// outside the calendar.
///
/// A patch update is published FOR a month, so the month is what the series is
/// built from, and every date it states is the start of one. The calendar is
/// `chrono`'s: the months a window spans, and the length of each of them, are
/// that crate's arithmetic rather than this module's.
fn month_of(at: SystemTime) -> Option<::chrono::NaiveDate> {
    use ::chrono::Datelike;
    ::chrono::DateTime::<::chrono::Utc>::from(at)
        .date_naive()
        .with_day(1)
}

/// The instant `month` begins at.
fn month_instant(month: ::chrono::NaiveDate) -> Option<SystemTime> {
    Some(SystemTime::from(month.and_hms_opt(0, 0, 0)?.and_utc()))
}

/// The `ServiceUpdateName` the patch update published for `month` carries: the
/// service, the month's own abbreviation, the kind of update and the month
/// itself.
///
/// The same string on every store that covers the month, so a client that read
/// it once can name it again to `BatchApplyUpdateAction`.
fn patch_update_name(month: ::chrono::NaiveDate) -> String {
    let abbreviation = month.format("%b").to_string().to_lowercase();
    format!(
        "{ARN_NAMESPACE}-{abbreviation}-patch-update-{}",
        month.format("%Y%m")
    )
}

/// `ServiceUpdateEngineVersion` for a patch update: "the Elasticache engine
/// version to which the update applies".
///
/// A patch update applies to every release from a version FLOOR onwards rather
/// than to one release, so it reports that floor as the engine and the major
/// version it starts at — the oldest major the engines a patch update covers are
/// still offered in, read off the published engine-version catalog
/// ([`CACHE_ENGINE_VERSIONS`]) so the floor cannot drift from the versions this
/// service actually serves.
fn patched_version_line() -> String {
    let floor = CACHE_ENGINE_VERSIONS
        .iter()
        .filter(|row| PATCH_UPDATE_ENGINES.contains(&row.engine))
        .map(|row| row.engine_version)
        .min_by_key(|version| version_sort_key(version))
        .expect("the published engine-version catalog offers a version of a patched engine");
    let major = floor.split('.').next().unwrap_or(floor);
    // The engines share one version numbering, which Valkey continued, so the
    // floor is stated under the engine that numbering began with.
    format!("{DEFAULT_ENGINE} {major}.x and onwards")
}

/// The monthly engine patch updates the catalog publishes at `now`: one per
/// calendar month, from the month the store comes up in back over
/// [`PATCH_CATALOG_MONTHS`].
///
/// A month whose dates fall outside the calendar publishes nothing rather than a
/// date this service cannot state, which is the only way a row is left out.
fn published_patch_updates(now: SystemTime) -> Vec<ServiceUpdateRecord> {
    let Some(current) = month_of(now) else {
        return Vec::new();
    };
    let engine_version = patched_version_line();
    (0..PATCH_CATALOG_MONTHS)
        .filter_map(|age| {
            let month = current.checked_sub_months(::chrono::Months::new(age))?;
            Some(ServiceUpdateRecord {
                service_update_name: patch_update_name(month),
                engines: PATCH_UPDATE_ENGINES
                    .iter()
                    .map(|engine| (*engine).to_string())
                    .collect(),
                engine_version: engine_version.clone(),
                severity: PATCH_SEVERITY.to_string(),
                update_type: SERVICE_UPDATE_TYPE_ENGINE_PATCH.to_string(),
                description: PATCH_DESCRIPTION.to_string(),
                release_date: month_instant(month)?,
                recommended_apply_by_date: month_instant(
                    month.checked_add_months(::chrono::Months::new(PATCH_APPLY_BY_MONTHS))?,
                )?,
                end_date: month_instant(
                    month.checked_add_months(::chrono::Months::new(PATCH_END_MONTHS))?,
                )?,
                // A patch update is taken when the customer asks for it: it
                // replaces the engine binary every node runs, which is a
                // maintenance event on the resource.
                auto_update_after_recommended_apply_by_date: false,
                estimated_update_time: SERVICE_UPDATE_ESTIMATED_TIME_PER_NODE.to_string(),
            })
        })
        .collect()
}

/// One published service update, as this emulator holds it.
///
/// `ServiceUpdateStatus` is NOT stored: it follows from the update's dates and
/// the clock, so [`ServiceUpdateRecord::status`] derives it on every read
/// instead of letting a stored copy drift from the dates beside it.
#[derive(Debug, Clone)]
pub struct ServiceUpdateRecord {
    /// "The unique ID of the service update", and the identity
    /// `ServiceUpdateName` names it by.
    pub service_update_name: String,
    /// "The Elasticache engine to which the update applies" — the engines a
    /// resource has to run one of for this update to be an action on it.
    ///
    /// A LIST, because one published update applies to as many engines as the
    /// release behind it patched: the monthly engine patch update covers every
    /// engine whose releases it carries, while a security or end-of-life update
    /// names the one engine it was released for. `Engine` is one string on the
    /// wire, so [`Self::engine_label`] is what names them in it.
    pub engines: Vec<String>,
    /// "The Elasticache engine version to which the update applies."
    pub engine_version: String,
    /// One of `ServiceUpdateSeverity`'s values.
    pub severity: String,
    /// One of `ServiceUpdateType`'s values — see [`SERVICE_UPDATE_TYPE`].
    pub update_type: String,
    /// "Provides details of the service update."
    pub description: String,
    /// "The date when the service update is initially available."
    pub release_date: SystemTime,
    /// "The recommendend date to apply the service update in order to ensure
    /// compliance."
    pub recommended_apply_by_date: SystemTime,
    /// "The date after which the service update is no longer available."
    pub end_date: SystemTime,
    /// See [`PublishedUpdate::auto_update_after_recommended_apply_by_date`].
    pub auto_update_after_recommended_apply_by_date: bool,
    /// See [`SERVICE_UPDATE_ESTIMATED_TIME`].
    pub estimated_update_time: String,
}

impl ServiceUpdateRecord {
    /// `ServiceUpdate$Engine`: the engines this update applies to, named the way
    /// the catalog publishes them — one engine on its own, several separated by
    /// [`ENGINE_LIST_SEPARATOR`].
    pub fn engine_label(&self) -> String {
        self.engines.join(ENGINE_LIST_SEPARATOR)
    }

    /// Whether this update applies to a resource running `engine`.
    ///
    /// The one reading of `ServiceUpdate$Engine` as a question about a resource,
    /// so the report of the actions an update has
    /// (`DescribeUpdateActions`) and the batch calls that start and stop them
    /// cannot disagree about which resources an update is an action on. The
    /// comparison ignores ASCII case, because an engine name is stored lowercase
    /// and is not identified by its case.
    pub fn applies_to_engine(&self, engine: &str) -> bool {
        self.engines
            .iter()
            .any(|named| named.eq_ignore_ascii_case(engine))
    }

    /// This update's `ServiceUpdateStatus` at `now`.
    ///
    /// `ServiceUpdateEndDate` is "the date after which the service update is no
    /// longer available", so an update the clock has carried past it is
    /// `expired` and one still inside its window is `available`. The third
    /// status, `cancelled`, is the status of an update AWS withdrew before its
    /// end date; this emulator publishes none, and no operation in this service
    /// withdraws one, so no record ever reports it.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now >= self.end_date {
            SERVICE_UPDATE_EXPIRED
        } else {
            SERVICE_UPDATE_AVAILABLE
        }
    }

    /// This record as the modelled `ServiceUpdate`, with its status taken from
    /// the clock at `now`.
    pub fn to_modeled(&self, now: SystemTime) -> ServiceUpdate {
        ServiceUpdate {
            service_update_name: Some(self.service_update_name.clone()),
            service_update_release_date: Some(::aws_smithy_types::DateTime::from(self.release_date)),
            service_update_end_date: Some(::aws_smithy_types::DateTime::from(self.end_date)),
            service_update_severity: Some(self.severity.clone()),
            service_update_recommended_apply_by_date: Some(::aws_smithy_types::DateTime::from(
                self.recommended_apply_by_date,
            )),
            service_update_status: Some(self.status(now).to_string()),
            service_update_description: Some(self.description.clone()),
            service_update_type: Some(self.update_type.clone()),
            engine: Some(self.engine_label()),
            engine_version: Some(self.engine_version.clone()),
            auto_update_after_recommended_apply_by_date: Some(
                self.auto_update_after_recommended_apply_by_date,
            ),
            estimated_update_time: Some(self.estimated_update_time.clone()),
        }
    }
}

/// The published service-update catalog, keyed by `ServiceUpdateName`.
///
/// Three kinds of update make it up, which is what gives
/// `BatchApplyUpdateAction` / `DescribeUpdateActions` the names a client reads
/// off this catalog:
///
/// * an engine PATCH update per calendar month ([`published_patch_updates`]),
///   named `elasticache-<mon>-patch-update-<YYYYMM>` — the monthly cadence the
///   engines' own releases are carried onto the nodes on, and the bulk of the
///   catalog;
/// * a SECURITY update per engine per row of [`PUBLISHED_UPDATES`], named
///   `elasticache-<engine>-<slug>`: the service, the engine the update applies
///   to and the row's own [`PublishedUpdate::slug`];
/// * an END-OF-LIFE update per resource kind per row of
///   [`PUBLISHED_EOL_UPDATES`], named
///   `elasticache-<engine-name>-<major>-eol-<resource-kind>`.
///
/// Every entry is fixed by the catalog — its name, its engines, its severity,
/// its type AND its three dates — so a client that reads it twice, or reads it
/// from two stores of one emulator, sees one catalog. The monthly series is the
/// one thing the catalog states RELATIVELY: an update is published for a month,
/// so which months the series covers is taken once, from the clock the store
/// comes up on, and then holds for the life of that store. A `BTreeMap` is what
/// gives `DescribeServiceUpdates` the stable total order its `Marker` indexes
/// into.
pub fn published_service_updates() -> BTreeMap<String, ServiceUpdateRecord> {
    let mut catalog = BTreeMap::new();
    for record in published_patch_updates(SystemTime::now()) {
        catalog.insert(record.service_update_name.clone(), record);
    }
    for row in &PUBLISHED_UPDATES {
        for engine in ENGINES {
            let name = format!("{ARN_NAMESPACE}-{engine}-{}", row.slug);
            let engine_version = default_engine_version(engine);
            catalog.insert(
                name.clone(),
                ServiceUpdateRecord {
                    service_update_name: name,
                    engines: vec![engine.to_string()],
                    engine_version: engine_version.to_string(),
                    severity: row.severity.to_string(),
                    update_type: SERVICE_UPDATE_TYPE.to_string(),
                    description: row.description.to_string(),
                    release_date: published_date(row.release_date),
                    recommended_apply_by_date: published_date(row.recommended_apply_by_date),
                    end_date: published_date(row.end_date),
                    auto_update_after_recommended_apply_by_date: row
                        .auto_update_after_recommended_apply_by_date,
                    estimated_update_time: SERVICE_UPDATE_ESTIMATED_TIME.to_string(),
                },
            );
        }
    }
    for (engine, engine_in_name, product_label, major_in_name, version_line) in
        PUBLISHED_EOL_UPDATES
    {
        for (kind_in_name, kind_words) in EOL_RESOURCE_KINDS {
            let name =
                format!("{ARN_NAMESPACE}-{engine_in_name}-{major_in_name}-eol-{kind_in_name}");
            catalog.insert(
                name.clone(),
                ServiceUpdateRecord {
                    service_update_name: name,
                    engines: vec![engine.to_string()],
                    // "The Elasticache engine version to which the update
                    // applies": an end-of-life update applies to a whole
                    // version LINE rather than to one release, so the version
                    // it reports is the engine and that line.
                    engine_version: format!("{engine} {version_line}"),
                    severity: EOL_SEVERITY.to_string(),
                    update_type: SERVICE_UPDATE_TYPE_ENGINE_MAJOR_VERSION.to_string(),
                    // "Provides details of the service update": the opening
                    // sentence is the published wording of a major-version
                    // upgrade, transcribed; what follows it is this catalog's
                    // own statement of which resources the update is to be
                    // applied to and from which version line, composed from the
                    // row's columns rather than transcribed — see
                    // `EOL_RESOURCE_KINDS` and `PUBLISHED_EOL_UPDATES`.
                    description: format!(
                        "ElastiCache for {product_label} major version upgrade. Apply this \
                         update to {kind_words} with {product_label} version {version_line} to \
                         move them onto a supported major version."
                    ),
                    release_date: published_date(EOL_RELEASE_DATE),
                    recommended_apply_by_date: published_date(CATALOG_OPEN_APPLY_BY),
                    end_date: published_date(CATALOG_OPEN_END),
                    // A major version upgrade changes what the resource runs,
                    // so it is applied when the customer asks for it rather
                    // than automatically once the apply-by date has passed.
                    auto_update_after_recommended_apply_by_date: false,
                    estimated_update_time: SERVICE_UPDATE_ESTIMATED_TIME_PER_NODE.to_string(),
                },
            );
        }
    }
    catalog
}
