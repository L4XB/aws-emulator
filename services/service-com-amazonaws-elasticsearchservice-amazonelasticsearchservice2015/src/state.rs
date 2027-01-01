// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015 service.
//!
//! The service's primary resource is the Elasticsearch **domain**. One
//! [`Domain`] record is the single source of truth for every answer the domain
//! operations give: `CreateElasticsearchDomain` inserts it,
//! `UpdateElasticsearchDomainConfig` merges into it,
//! `DescribeElasticsearchDomain` / `DescribeElasticsearchDomains` /
//! `DescribeElasticsearchDomainConfig` / `ListDomainNames` read it, and
//! `DeleteElasticsearchDomain` removes it.
//!
//! Every per-option `*Status` wrapper the model declares is BUILT FROM the
//! stored [`OptionRecord`] (its creation date, its update date and the config
//! version it last changed at) and from the domain change that wrote it
//! ([`Domain::option_status`]), never fabricated per response — so two reads of
//! an unchanged domain agree and a read never has to write.
//!
//! A domain's tag set lives on that same record: `AddTags` merges into it,
//! `ListTags` reads it and `RemoveTags` drops the keys it names, all addressed
//! by the ARN the create reported.
//!
//! A [`Package`] carries its own content history — one [`PackageVersionRecord`]
//! per revision, appended by `CreatePackage` and `UpdatePackage` — and a
//! [`DomainPackage`] records one package installed on one domain, which
//! `AssociatePackage` writes and the two list operations read. Every package a
//! package read reports or resolves an id against is one VISIBLE to the account
//! ([`ComAmazonawsElasticsearchserviceAmazonelasticsearchservice2015State::visible_packages`]):
//! one this store holds for the Region the call was signed for, or one the
//! SERVICE publishes ([`published_packages`]) and every account therefore sees.
//! The listing, the per-id reads and the associations all answer from that one
//! set, so a package a listing names is a package a later read can resolve.
//!
//! The other resource this store holds is the outbound
//! [`CrossClusterSearchConnection`]: `CreateOutboundCrossClusterSearchConnection`
//! mints one and `DescribeOutboundCrossClusterSearchConnections` reports it. Its
//! status is COMPUTED from the stored validation outcome and the instant that
//! outcome falls due, for the same reason: reporting it must not write.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

// The 2021-01-01 OpenSearch surface of this SAME service, which is where the releases
// the service runs are published — one statement of them for both surfaces, reached the
// way this crate's other shared catalogs are ([`instance_type_limits`],
// [`published_package_catalog`]).
use ::service_com_amazonaws_opensearch_amazonopensearchservice::state as opensearch;

// The service's modelled shapes. They are the stored representation as well as
// the wire one: a second, parallel set of structs here would let a describe and
// an update drift apart.
#[allow(unused_imports)]
use crate::ops::types::*;

/// The input constraints this surface applies ITSELF — the ones the boundary
/// walk in front of a handler cannot reach — and how a refusal of one is worded.
mod request_constraints;
pub use request_constraints::*;

/// The indexes and documents a domain's own cluster holds, which its REST data
/// plane ([`crate::service::domain_rest`]) reads and writes.
mod search_indexes;
pub use search_indexes::*;

/// The version upgrade of one domain — the in-place one and the cloned blue/green
/// one `UpdateClone` drives — and the configuration changes a domain records.
mod domain_upgrade;
pub use domain_upgrade::*;

/// The domains the 2021-01-01 OpenSearch surface of this same service holds: one resource
/// published through two API versions, so this surface's reads resolve a domain there as
/// well as in this store.
pub mod opensearch_surface;

/// The instance-type catalog both API surfaces of this service publish — which releases
/// offer a type, which node roles it serves and what each role can be scaled to — read
/// through this surface's own spelling of a type.
mod instance_type_limits;
pub use instance_type_limits::*;

/// The region an ARN or endpoint uses when the request carries no SigV4
/// credential scope to read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The config version `CreateElasticsearchDomain` stamps on every option it
/// stores; `UpdateElasticsearchDomainConfig` bumps it from there.
pub const FIRST_CONFIG_VERSION: i32 = 1;

/// How many domains one account may hold in one region before
/// `CreateElasticsearchDomain` answers the modelled `LimitExceededException`
/// ("an exception for trying to create more than allowed resources").
///
/// 100 is the service's documented default quota for domains per account per
/// Region. Enforcing it keeps the store's entry count bounded by a stated
/// service limit rather than by how many creates a caller issues, and makes the
/// modelled limit error reachable for callers that test their own
/// limit handling.
pub const MAX_DOMAINS_PER_REGION: usize = 100;

/// A hard ceiling on the WHOLE store, across every region.
///
/// [`MAX_DOMAINS_PER_REGION`] alone does not bound it: the region is read from
/// the request's own credential scope, so a caller that varies that field would
/// get a fresh per-region allowance each time. This cap dominates the single
/// growth site instead — at most `MAX_DOMAINS_TOTAL` records can exist however
/// many regions are addressed, and a region partition exists only while it holds
/// a record, so the number of partitions is bounded by the same number. It sits
/// well above the per-region quota, so no single region's allowance is clipped
/// by it.
pub const MAX_DOMAINS_TOTAL: usize = 1_000;

/// The most domain names ONE batch domain-describe may name.
///
/// `DomainNameList` declares no maximum, so the bound is the service's own: the
/// batch describe reports one `ElasticsearchDomainStatus` per name it is given, and
/// the service caps the batch at five rather than letting one request choose the size
/// of its answer. Recorded behaviour of the batch describe on this surface and on the
/// 2021-01-01 one, which word the refusal in their own terms but cap at the same
/// number.
pub const DESCRIBE_DOMAINS_BATCH_LIMIT: usize = 5;

/// `ValidationException` for a batch domain-describe naming more domains than one
/// call may describe.
///
/// A FIXED sentence apart from the limit itself: it states the cap the request has to
/// stay within and quotes nothing of the request back — neither how many names it
/// carried nor which they were — so a caller is told the rule rather than its own
/// input. This surface describes ELASTICSEARCH domains and says so, which is how the
/// sentence differs from the 2021-01-01 surface's.
pub fn too_many_elasticsearch_domain_names() -> ValidationException {
    ValidationException {
        message: Some(format!(
            "Please provide a maximum of {DESCRIBE_DOMAINS_BATCH_LIMIT} Elasticsearch domain \
             names to describe."
        )),
    }
}

/// The largest access-policy document a domain may carry, in bytes.
///
/// AWS documents a maximum domain access policy size of 100 KB. It is also the
/// bound on the largest caller-supplied payload one stored record retains, since
/// `PolicyDocument` itself declares no length constraint for the boundary
/// validator to enforce.
pub const MAX_ACCESS_POLICY_BYTES: usize = 100 * 1024;

/// `Some(reason)` when an access-policy document is larger than the documented
/// maximum. The reason names the member and its constraint.
pub fn access_policy_refusal(policy: &str) -> Option<String> {
    (policy.len() > MAX_ACCESS_POLICY_BYTES).then(|| {
        format!(
            "AccessPolicies document of {len} bytes failed to satisfy constraint: \
             an access policy must not be larger than {max} bytes",
            len = policy.len(),
            max = MAX_ACCESS_POLICY_BYTES
        )
    })
}

/// The longest snapshot suspension `AutomatedSnapshotPauseOptions` accepts, in
/// seconds.
///
/// Straight from that member's own documentation: "Maximum suspension duration:
/// 3 days."
pub const MAX_SNAPSHOT_PAUSE_SECONDS: f64 = 3.0 * 24.0 * 60.0 * 60.0;

/// The key one domain is stored under: the region it was created in and its
/// name.
pub fn domain_key(region: &str, domain_name: &str) -> (String, String) {
    (region.to_string(), domain_name.to_string())
}

/// `Some(reason)` when a requested snapshot-suspension window cannot hold:
/// either it ends before it starts, or it is longer than the documented
/// three-day maximum. The reason names the member and its constraint, so the
/// caller can fix the request from the message alone.
///
/// A half-specified window (a start with no end, or an end with no start) is
/// stored as given: the model makes both members optional and documents no rule
/// for one without the other, so there is no bound to apply and inventing a
/// refusal here would refuse a request the service accepts.
pub fn snapshot_pause_refusal(options: &AutomatedSnapshotPauseRequestOptions) -> Option<String> {
    let start = options.start_time.as_ref()?.as_secs_f64();
    let end = options.end_time.as_ref()?.as_secs_f64();
    if end < start {
        return Some(
            "AutomatedSnapshotPauseOptions.EndTime must not be earlier than \
             AutomatedSnapshotPauseOptions.StartTime"
                .to_string(),
        );
    }
    let days = (end - start) / (24.0 * 60.0 * 60.0);
    (end - start > MAX_SNAPSHOT_PAUSE_SECONDS).then(|| {
        format!(
            "AutomatedSnapshotPauseOptions suspension window of {days:.2} days failed to satisfy \
             constraint: maximum suspension duration is 3 days"
        )
    })
}

/// How long an IN-PLACE change to a domain that already exists — a
/// configuration change, a version upgrade, a package being installed on it —
/// stays `Processing` before the clock makes it `Active`.
///
/// The emulator CHOOSES this span: the real work takes minutes, which no caller
/// of an emulator can wait for. It is deliberately non-zero, because such a
/// change leaves the domain USABLE throughout: a client does not have to wait it
/// out before touching the domain, so the window costs it nothing and is what
/// keeps the modelled in-flight readings — `DomainStatus.Processing == true`
/// with `DomainProcessingStatus == "Modifying"`, an option's
/// `OptionStatus.State == "Processing"` — and the refusals this surface raises
/// from a domain that is mid-change observable to the call a client makes
/// straight after the one that asked for it. Nothing sleeps for it: the due
/// instant is stored and compared against the clock on each read.
///
/// The domain's CREATE is the one change a client must wait out before it can
/// use the domain at all, and it settles on its own span
/// ([`DOMAIN_CREATION_SPAN`]).
const PROVISIONING_SPAN: std::time::Duration = std::time::Duration::from_millis(500);

/// How long a domain the create has just minted stays `Creating` before the
/// clock makes it `Active`.
///
/// ZERO: the transition is due the instant `CreateElasticsearchDomain` answers.
/// That call RENDERS the record it has just written, at exactly that instant, so
/// the create's own response still reports the modelled in-flight reading —
/// `DomainStatus.Processing == true` with `DomainProcessingStatus ==
/// "Creating"`, and `OptionStatus.State == "Processing"` on every option it
/// stored — while every report taken AFTER it, necessarily at a later instant,
/// reads the domain settled: `Processing == false`, `Active`, with its endpoint
/// published.
///
/// It is zero because of what a creation GATES. The documented workflow behind a
/// new domain is create, poll the describe until the domain is settled, then use
/// it, and a client cannot tell a finished domain from one still being created
/// on any other reading; the poll it takes therefore has to converge inside the
/// handful of calls it makes, not inside however much wall-clock time it has
/// left. A span a later request could still out-wait costs such a client a whole
/// poll interval per create, and a client whose wait is already spent never
/// reaches the domain it owns at all. An in-place change to a domain that
/// already exists gates nothing that way and keeps its window
/// ([`PROVISIONING_SPAN`]).
///
/// Nothing sleeps for it either: the instant is stored on the record
/// ([`Domain::active_at`]) and compared against the clock on each read, and no
/// read moves it.
const DOMAIN_CREATION_SPAN: std::time::Duration = std::time::Duration::ZERO;

/// How long the copy a package import starts takes before the clock makes the
/// package [`PACKAGE_STATUS_AVAILABLE`] and the revision that import recorded the
/// version its content is in place at.
///
/// Longer than [`PROVISIONING_SPAN`] because of what this window is FOR: the state a
/// client reads WHILE the copy is in flight — the `COPYING` status and the revision
/// whose content is still the one in place behind the one being copied — neither of
/// which a client observes if the window has closed before it makes the handful of
/// calls that follow the import (reading the package back, reading its version
/// history, releasing it). A client of a service that takes many minutes over a copy
/// samples seconds apart, so the window has to outlast those calls rather than the
/// round trip of one. Nothing sleeps for it: the due instant is stored on the record
/// and compared against the clock on each read.
const PACKAGE_COPY_SPAN: std::time::Duration = std::time::Duration::from_secs(3);

/// The precision every instant this surface reports is kept to, and the one
/// conversion ([`datetime_of`]) that turns a stored instant into a wire timestamp.
mod wire_timestamps;
pub(crate) use wire_timestamps::datetime_of;

/// The region to build this request's ARNs and endpoints from: the SigV4
/// credential scope's region, else [`DEFAULT_REGION`].
pub fn request_region(headers: &::http::HeaderMap) -> String {
    ::emulator_server::sigv4_credential_scope(headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// `DomainId` — the account the domain lives in and its name, the shape AWS
/// reports (`<account id>/<domain name>`).
pub fn domain_id(domain_name: &str) -> String {
    format!("{}/{}", ::engine::emulator_account_id(), domain_name)
}

/// The domain's ARN: `arn:aws:es:<region>:<account>:domain/<name>` (the model's
/// own `es` ARN namespace, and the `CreateVpcEndpoint` `DomainArn` pattern).
pub fn domain_arn(region: &str, domain_name: &str) -> String {
    ::engine::emulator_arn("es", region, &format!("domain/{domain_name}"))
}

/// The domain's search endpoint:
/// `search-<name>-<suffix>.<region>.es.amazonaws.com`.
///
/// AWS's suffix is an opaque, per-domain token. Here it is the leading 26 hex
/// digits of a SHA-256 over the domain name and the store's monotonic sequence
/// number, so it is a valid DNS label, unique per created domain, and stable for
/// the life of that domain (every read returns the stored string).
///
/// This is the NAME AWS gives that endpoint, and the data plane serves it for a
/// client that resolves AWS's own hosts (the host-style claim of
/// [`crate::service::domain_rest`]). It is NOT what the control plane publishes:
/// a client of this emulator resolves this host nowhere, so the address it is
/// handed is the one it can reach ([`published_domain_address`]).
pub fn domain_endpoint(domain_name: &str, region: &str, seq: u64) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(format!("{domain_name}/{seq}").as_bytes());
    let hex = hex::encode(digest);
    format!(
        "search-{domain_name}-{suffix}.{region}.es.amazonaws.com",
        suffix = &hex[..26]
    )
}

/// The segment that names THIS service's data plane behind the reserved path
/// namespace every data plane of this emulator is addressed under.
///
/// The `es` endpoint prefix this model publishes, with the API version that
/// separates it from the modern Amazon OpenSearch Service model — which shares
/// the `es` signing name, endpoint prefix and ARN namespace and serves a data
/// plane of its own. The two segments are therefore disjoint, so a data-plane
/// request has exactly one claimant whichever of the two APIs created the domain
/// it names.
pub const DATA_PLANE_SEGMENT: &str = "es-2015-01-01";

/// The address `ElasticsearchDomainStatus$Endpoint` PUBLISHES for a domain's
/// data plane: the endpoint THIS emulator answers on, with the reserved path
/// that names this service's data plane and the domain behind it
/// (`<host>:<port>/_aws/es-2015-01-01/<domain-name>`).
///
/// The member is "the Elasticsearch domain endpoint that you use to submit index
/// and search requests", so a client builds its requests on the value it is
/// handed and sends them there. The host [`domain_endpoint`] spells is the name
/// AWS gives that endpoint and it resolves NOWHERE for a client of this
/// emulator: handing it out announces an address nothing answers at, so the data
/// plane the control plane says it provisioned could not be reached at all. What
/// a client can reach is the one endpoint this process serves its whole surface
/// at, which is why the domain is named in the PATH — the addressing
/// `service_common::data_plane_addressing` states for every data plane of this
/// emulator and [`crate::service::domain_rest`] resolves.
///
/// `emulator_endpoint` is that endpoint's `host[:port]`
/// ([`emulator_endpoint_authority`]).
pub fn published_domain_address(emulator_endpoint: &str, domain_name: &str) -> String {
    format!(
        "{emulator_endpoint}/{}/{DATA_PLANE_SEGMENT}/{domain_name}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The `host[:port]` of the endpoint this emulator answers on, as every URL a
/// handler hands out names: `OperationContext::endpoint`, "the base URL a later
/// request addresses… Callers send normally signed requests to it", without its
/// scheme — because what a domain publishes is an address a client appends a
/// path to, not a URL.
///
/// It is the data port's own published base, so it does not depend on which host
/// the request that read it carried: a domain created through an in-process call
/// of another service publishes the same address as one a client created itself.
///
/// The reading itself is the shared one every plane of this emulator publishes
/// its address by (`service_common::data_plane_addressing`), so this service
/// cannot drift from it.
pub fn emulator_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)
}

/// The engine the domain runs, derived from `ElasticsearchVersion`.
///
/// `ElasticsearchVersionString`'s pattern admits three forms — `X.Y`,
/// `OpenSearch_X.Y` and `OS_X.Y` — and `EngineType` has exactly two values, so
/// the prefixed forms are OpenSearch and a bare `X.Y` is Elasticsearch. A domain
/// created without a version is an Elasticsearch domain, this service's own
/// engine.
pub fn engine_type_of(version: Option<&str>) -> &'static str {
    match version {
        Some(v) if v.starts_with("OpenSearch_") || v.starts_with("OS_") => "OpenSearch",
        _ => "Elasticsearch",
    }
}

/// One engine release of the inventory this service answers upgrade paths over.
///
/// A release plays TWO parts in that answer, and the two sets are not the same
/// one: a domain created at any time in the service's history may still be
/// RUNNING a release, which makes it a source of an upgrade, while the releases
/// an upgrade may move a domain ONTO are only those the service still offers as
/// a target. A minor retired as a target therefore keeps its row in the matrix —
/// its own upgrade paths — but appears in nobody's `TargetVersions`.
#[derive(Debug, Clone, Copy)]
pub struct EngineRelease {
    /// The release as `ElasticsearchVersionString` spells it (`X.Y` for the
    /// Elasticsearch line, `OpenSearch_X.Y` for the OpenSearch line).
    pub version: &'static str,
    /// Whether an in-place upgrade may move a domain ONTO this release.
    pub upgrade_target: bool,
}

/// Every engine release this service answers an upgrade path for, oldest first.
///
/// The model constrains only the FORM of a version string
/// (`ElasticsearchVersionString`'s pattern — `X.Y`, `OpenSearch_X.Y`, `OS_X.Y`),
/// never which releases exist, so which releases the service RUNS is a statement
/// the service makes, not one the model carries. A domain is ONE resource
/// published through two API versions, so that statement is made ONCE — in the
/// shared published catalog ([`opensearch::SUPPORTED_ENGINE_VERSIONS`], the set
/// the 2021-01-01 surface lists and builds its own upgrade table from) — and
/// read here in this surface's spelling of a release
/// ([`opensearch::legacy_engine_version`]: a bare `X.Y` for the Elasticsearch
/// line, `OpenSearch_X.Y` for the OpenSearch one). A release the service adds to
/// the line it currently runs is therefore published by both surfaces from that
/// one row, and this surface cannot answer over a catalog the other has moved
/// past.
///
/// Two further statements of the shared catalog shape the rows:
///
/// * the floor the service offers an upgrade FROM
///   ([`opensearch::UPGRADE_OFFERED_FROM`]) — a release older than it is still
///   one a domain can be RUNNING, but the service publishes no upgrade path out
///   of it, so the inventory has no row for it;
/// * whether the service offers an upgrade TO a release
///   ([`opensearch::offers_upgrade_to`]), which is what `upgrade_target`
///   records: inside the 5.x line only its last minor is still a destination and
///   the 6.x line is entered at 6.3, so those early minors keep their own rows —
///   a domain may still be running one — while appearing in nobody's
///   `TargetVersions`.
///
/// The order is the shared catalog's own, oldest first: the order the published
/// upgrade table states its rows in, which nothing here re-sorts.
pub fn engine_releases() -> Vec<EngineRelease> {
    let floor = opensearch::upgrade_rank(opensearch::UPGRADE_OFFERED_FROM);
    opensearch::SUPPORTED_ENGINE_VERSIONS
        .iter()
        .copied()
        .filter(|version| opensearch::upgrade_rank(version) >= floor)
        .map(|version| EngineRelease {
            version: opensearch::legacy_engine_version(version),
            upgrade_target: opensearch::offers_upgrade_to(version),
        })
        .collect()
}

/// The oldest Elasticsearch release the migration onto the OpenSearch line may
/// start from, as its order key ([`version_order`]) — Elasticsearch 6.8.
///
/// The service's own documentation of the move off Elasticsearch names 6.8 and
/// the 7.x line as the releases an in-place upgrade can carry onto OpenSearch; a
/// domain on an older Elasticsearch release steps up its own line first, which
/// is why the lineage boundary is open from here and not from every
/// Elasticsearch release.
const OPENSEARCH_MIGRATION_FROM: (u8, u32, u32) = (0, 6, 8);

/// One version's place in the upgrade order: its lineage (Elasticsearch before
/// OpenSearch — a domain moves from the one to the other and never back), then
/// its major and its minor as numbers, so `7.10` sorts after `7.9` rather than
/// before it.
///
/// `None` for a string outside the three forms the model's pattern admits.
pub fn version_order(version: &str) -> Option<(u8, u32, u32)> {
    let (lineage, number) = match version.split_once('_') {
        Some(("OpenSearch" | "OS", number)) => (1u8, number),
        Some(_) => return None,
        None => (0u8, version),
    };
    let (major, minor) = number.split_once('.')?;
    Some((lineage, major.parse().ok()?, minor.parse().ok()?))
}

/// The inventory in upgrade order, each release with its order key.
fn ordered_versions() -> Vec<((u8, u32, u32), EngineRelease)> {
    let mut catalog: Vec<((u8, u32, u32), EngineRelease)> = engine_releases()
        .into_iter()
        .filter_map(|release| version_order(release.version).map(|order| (order, release)))
        .collect();
    catalog.sort_unstable_by_key(|(order, _)| *order);
    catalog
}

/// The versions ONE in-place upgrade can move a domain running `version` onto,
/// in upgrade order.
///
/// A target is always a release the service still OFFERS as a destination
/// (`EngineRelease::upgrade_target`), and the upgrade steps through the
/// inventory: from any version a domain reaches every LATER offered release of
/// its own major, and a major boundary is crossed only from the last release of
/// a major, into the releases of the major that follows it — so the last 2.x
/// OpenSearch release reaches the 3.x ones, while an early minor of a line
/// reaches only the later minors of that same line. The one boundary that is
/// open from more than the last release of a major is the migration out of
/// Elasticsearch: from [`OPENSEARCH_MIGRATION_FROM`] onwards an Elasticsearch
/// domain also reaches the first OpenSearch major, which is how a current
/// Elasticsearch domain is moved onto OpenSearch without first stepping to the
/// last Elasticsearch release. A version the inventory does not carry is placed
/// in the same order and answered by the same rule; a string outside the
/// modelled forms reaches nothing.
pub fn compatible_target_versions(version: &str) -> Vec<String> {
    let Some(source) = version_order(version) else {
        return Vec::new();
    };
    let catalog = ordered_versions();
    let source_major = (source.0, source.1);

    // The majors the inventory carries, in order, so "the major after this one"
    // is a single step along that list.
    let mut majors: Vec<(u8, u32)> = catalog
        .iter()
        .map(|((lineage, major, _), _)| (*lineage, *major))
        .collect();
    majors.dedup();

    // The last release of the source's own major: only a domain sitting at or
    // past it may cross into the next major.
    let last_of_source_major = catalog
        .iter()
        .filter(|((lineage, major, _), _)| (*lineage, *major) == source_major)
        .map(|(order, _)| *order)
        .next_back();
    let next_major = match last_of_source_major {
        Some(last) if source >= last => majors
            .iter()
            .position(|major| *major == source_major)
            .and_then(|at| majors.get(at + 1))
            .copied(),
        Some(_) => None,
        // A major the inventory carries no release of at all: the boundary to
        // cross is into the first major after it.
        None => majors
            .iter()
            .find(|(lineage, major)| (*lineage, *major) > source_major)
            .copied(),
    };

    // The lineage boundary: the first OpenSearch major the inventory carries is
    // reachable from every Elasticsearch release the migration is open from,
    // not only from the last one of its major.
    let first_opensearch_major = (source.0 == 0 && source >= OPENSEARCH_MIGRATION_FROM)
        .then(|| majors.iter().find(|(lineage, _)| *lineage == 1).copied())
        .flatten();

    catalog
        .into_iter()
        .filter(|(order, release)| {
            let major = (order.0, order.1);
            release.upgrade_target
                && *order > source
                && (major == source_major
                    || Some(major) == next_major
                    || Some(major) == first_opensearch_major)
        })
        .map(|(_, release)| release.version.to_string())
        .collect()
}

/// One source version's `CompatibleVersionsMap`: the version a domain is on and
/// the versions one upgrade reaches from it.
pub fn compatible_versions_map(version: &str) -> CompatibleVersionsMap {
    CompatibleVersionsMap {
        source_version: Some(version.to_string()),
        target_versions: Some(compatible_target_versions(version)),
    }
}

/// Every release an upgrade can move a domain OFF, with the versions it reaches
/// — what `GetCompatibleElasticsearchVersions` answers when the request names no
/// domain. It spans the whole inventory, the legacy lines included, since a
/// domain may still be running one of them; a release nothing is reachable from
/// (the newest one) carries no entry, since it is the source of no upgrade.
pub fn compatible_versions_catalog() -> Vec<CompatibleVersionsMap> {
    engine_releases()
        .iter()
        .map(|release| compatible_versions_map(release.version))
        .filter(|map| {
            map.target_versions
                .as_ref()
                .is_some_and(|targets| !targets.is_empty())
        })
        .collect()
}

/// One configuration option as stored: its value plus the provenance the
/// model's `OptionStatus` reports.
///
/// The option's STATE is not stored here: an option is applied by the domain
/// change that wrote it, so whether it is still `Processing` follows from that
/// change ([`Domain::option_processing`]) and from nothing of its own.
#[derive(Debug, Clone)]
pub struct OptionRecord<T> {
    /// The option's current value.
    pub value: T,
    /// When this option was first set on the domain.
    pub creation_date: SystemTime,
    /// When it last changed, which is the instant of the domain change that
    /// wrote it.
    pub update_date: SystemTime,
    /// The domain's config version at that change.
    pub update_version: i32,
}

impl<T> OptionRecord<T> {
    /// Record an option set for the first time, at config version `version`.
    pub fn new(value: T, now: SystemTime, version: i32) -> Self {
        Self {
            value,
            creation_date: now,
            update_date: now,
            update_version: version,
        }
    }

    /// Replace the option's value, which puts it into the domain change running
    /// at `now` and stamps it with the new config version.
    pub fn replace(&mut self, value: T, now: SystemTime, version: i32) {
        self.value = value;
        self.update_date = now;
        self.update_version = version;
    }
}

/// Store `value` into `slot` when the request supplied one, leaving the stored
/// value untouched when it did not. Answers whether anything was written, which
/// is what decides that a config version bump is owed.
pub fn apply_option<T>(
    slot: &mut Option<OptionRecord<T>>,
    value: Option<T>,
    now: SystemTime,
    version: i32,
) -> bool {
    let Some(value) = value else {
        return false;
    };
    match slot {
        Some(record) => record.replace(value, now, version),
        None => *slot = Some(OptionRecord::new(value, now, version)),
    }
    true
}

/// The `VolumeType` whose per-volume IOPS and throughput are PROVISIONED rather
/// than fixed by the volume's size — the general-purpose SSD type of
/// `VOLUME_TYPE_VALUES`.
pub const VOLUME_TYPE_GP3: &str = "gp3";

/// The IOPS such a volume is provisioned with when the request names none: the
/// baseline every volume of that type comes up with, and the smallest figure one
/// may be provisioned at.
pub const GP3_BASELINE_IOPS: i32 = 3_000;

/// The throughput, in MiB/s, such a volume is provisioned with when the request
/// names none — likewise that type's baseline and smallest figure.
pub const GP3_BASELINE_THROUGHPUT_MIB: i32 = 125;

/// The EBS configuration a domain is PROVISIONED with, given the one its request
/// named.
///
/// `EBSOptions$Iops` is "the IOPS for Provisioned IOPS And GP3 EBS volume (SSD)"
/// and `EBSOptions$Throughput` "the Throughput for GP3 EBS volume (SSD)": those
/// figures are provisioned per volume, so a [`VOLUME_TYPE_GP3`] volume whose
/// request named neither comes up at that type's baseline
/// ([`GP3_BASELINE_IOPS`], [`GP3_BASELINE_THROUGHPUT_MIB`]) and carries it from
/// then on. A figure the request DID name is kept exactly as it came, and a
/// volume type that provisions neither (the magnetic and the other
/// general-purpose SSD type) is stored unchanged — the provisioned-IOPS type
/// takes its IOPS from the request alone, and no type but `gp3` provisions
/// throughput.
///
/// Applied where the configuration is STORED (the create and the update), so
/// every later read of the domain's status and of its config reports the figures
/// the volume actually runs at rather than nothing.
pub fn provisioned_ebs_options(mut options: EBSOptions) -> EBSOptions {
    if options.volume_type.as_deref() == Some(VOLUME_TYPE_GP3) {
        options.iops = options.iops.or(Some(GP3_BASELINE_IOPS));
        options.throughput = options.throughput.or(Some(GP3_BASELINE_THROUGHPUT_MIB));
    }
    options
}

/// The subnets and security groups a VPC domain was created with, as the
/// `VPCDerivedInfo` the read operations report.
///
/// `VpcId` and `AvailabilityZones` are left unset: both are derived from the
/// subnets by EC2, which this emulator holds no state for, and the model makes
/// them optional.
pub fn vpc_derived_info(options: VPCOptions) -> VPCDerivedInfo {
    VPCDerivedInfo {
        vpc_id: None,
        subnet_ids: options.subnet_ids,
        availability_zones: None,
        security_group_ids: options.security_group_ids,
    }
}

/// `AdvancedSecurityOptionsInput` as the `AdvancedSecurityOptions` the read
/// operations report.
///
/// `MasterUserOptions` is deliberately dropped rather than stored: it carries
/// `MasterUserPassword`, and the output shape has no member for it, so keeping
/// it would only risk disclosing a credential the caller supplied.
pub fn advanced_security_options(input: AdvancedSecurityOptionsInput) -> AdvancedSecurityOptions {
    AdvancedSecurityOptions {
        enabled: input.enabled,
        internal_user_database_enabled: input.internal_user_database_enabled,
        saml_options: input.saml_options.map(saml_options_output),
        anonymous_auth_disable_date: None,
        anonymous_auth_enabled: input.anonymous_auth_enabled,
    }
}

/// `SAMLOptionsInput` as the `SAMLOptionsOutput` the read operations report.
/// `MasterUserName` and `MasterBackendRole` have no output member, so they are
/// not carried over.
fn saml_options_output(input: SAMLOptionsInput) -> SAMLOptionsOutput {
    SAMLOptionsOutput {
        enabled: input.enabled,
        idp: input.idp,
        subject_key: input.subject_key,
        roles_key: input.roles_key,
        session_timeout_minutes: input.session_timeout_minutes,
    }
}

/// `AutoTuneOptionsInput` (what create takes) as the `AutoTuneOptions` both the
/// store and `UpdateElasticsearchDomainConfig` use. `RollbackOnDisable` has no
/// create-time input member, so it stays unset until an update sets it.
pub fn auto_tune_options(input: AutoTuneOptionsInput) -> AutoTuneOptions {
    AutoTuneOptions {
        desired_state: input.desired_state,
        rollback_on_disable: None,
        maintenance_schedules: input.maintenance_schedules,
    }
}

/// Every configuration option of one domain, each with its own provenance: the
/// merge target for `UpdateElasticsearchDomainConfig` and the source for both
/// `Describe*` operations.
#[derive(Debug, Clone)]
pub struct DomainConfigRecord {
    pub elasticsearch_version: Option<OptionRecord<String>>,
    /// Not optional: `ElasticsearchDomainStatus.ElasticsearchClusterConfig` is
    /// `@required`, so a domain always has one.
    pub cluster_config: OptionRecord<ElasticsearchClusterConfig>,
    pub ebs_options: Option<OptionRecord<EBSOptions>>,
    pub access_policies: Option<OptionRecord<String>>,
    pub snapshot_options: Option<OptionRecord<SnapshotOptions>>,
    pub vpc_options: Option<OptionRecord<VPCDerivedInfo>>,
    pub cognito_options: Option<OptionRecord<CognitoOptions>>,
    pub encryption_at_rest_options: Option<OptionRecord<EncryptionAtRestOptions>>,
    pub node_to_node_encryption_options: Option<OptionRecord<NodeToNodeEncryptionOptions>>,
    /// Ordered so a response's option map is deterministic across reads.
    pub advanced_options: Option<OptionRecord<BTreeMap<String, String>>>,
    pub log_publishing_options: Option<OptionRecord<BTreeMap<String, LogPublishingOption>>>,
    pub catalog_options: Option<OptionRecord<CatalogOptions>>,
    pub domain_endpoint_options: Option<OptionRecord<DomainEndpointOptions>>,
    pub advanced_security_options: Option<OptionRecord<AdvancedSecurityOptions>>,
    pub auto_tune_options: Option<OptionRecord<AutoTuneOptions>>,
    pub deployment_strategy_options: Option<OptionRecord<DeploymentStrategyOptions>>,
    pub automated_snapshot_pause_options:
        Option<OptionRecord<AutomatedSnapshotPauseRequestOptions>>,
    pub use_case: Option<OptionRecord<String>>,
    pub engine_mode: Option<OptionRecord<String>>,
}

impl DomainConfigRecord {
    /// A config record holding only the cluster config, which every domain has.
    /// The caller stores the options the create request supplied with
    /// [`apply_option`].
    pub fn new(cluster_config: ElasticsearchClusterConfig, now: SystemTime) -> Self {
        Self {
            elasticsearch_version: None,
            cluster_config: OptionRecord::new(cluster_config, now, FIRST_CONFIG_VERSION),
            ebs_options: None,
            access_policies: None,
            snapshot_options: None,
            vpc_options: None,
            cognito_options: None,
            encryption_at_rest_options: None,
            node_to_node_encryption_options: None,
            advanced_options: None,
            log_publishing_options: None,
            catalog_options: None,
            domain_endpoint_options: None,
            advanced_security_options: None,
            auto_tune_options: None,
            deployment_strategy_options: None,
            automated_snapshot_pause_options: None,
            use_case: None,
            engine_mode: None,
        }
    }
}

/// One Elasticsearch domain, as stored.
#[derive(Debug, Clone)]
pub struct Domain {
    pub domain_id: String,
    pub domain_name: String,
    pub arn: String,
    pub deleted: bool,
    /// The domain's version upgrade — the one in flight, or the last one it ran.
    ///
    /// It is what decides the release the domain RUNS ([`Domain::running_version`]) and
    /// whether an upgrade is still processing, neither of which a read has to write:
    /// both follow from the instants the record stores.
    pub upgrade: Option<DomainUpgrade>,
    /// The configuration changes this domain recorded, oldest first and bounded by
    /// [`MAX_RECORDED_CHANGES`] — what a caller tracks by the `ChangeId` a call
    /// handed it.
    pub changes: Vec<DomainChange>,
    pub endpoint: Option<String>,
    /// The `host[:port]` of the emulator endpoint this domain was created
    /// through ([`emulator_endpoint_authority`]) — the address its data plane is
    /// PUBLISHED at ([`Domain::published_endpoint`]).
    ///
    /// Recorded once, at the create, and never on a read: what a domain
    /// publishes cannot depend on which request read it, so two readers hand a
    /// client the same address.
    pub published_at: String,
    /// The indexes this domain's cluster holds, keyed by index name. Written and
    /// read by the domain's own REST data plane
    /// ([`crate::service::domain_rest`]); deleting the domain releases them.
    pub indexes: BTreeMap<String, SearchIndex>,
    pub config: DomainConfigRecord,
    /// `CreateElasticsearchDomain.TagList`, as given.
    pub tags: Vec<Tag>,
    pub created_at: SystemTime,
    /// Bumped by every `UpdateElasticsearchDomainConfig` that changes an option.
    pub config_version: i32,
    pub last_updated: SystemTime,
    /// When the clock finishes the domain's current change.
    pub active_at: SystemTime,
}

/// When a change begun at `now` becomes `Active`. Stored, never slept on.
///
/// This is the span an IN-PLACE change takes ([`PROVISIONING_SPAN`]). A
/// domain's own creation settles on its own ([`creation_deadline`]).
pub fn active_deadline(now: SystemTime) -> SystemTime {
    now + PROVISIONING_SPAN
}

/// When the creation of a domain begun at `now` becomes `Active`: the instant
/// the create itself answers ([`DOMAIN_CREATION_SPAN`]). Stored, never slept on.
pub fn creation_deadline(now: SystemTime) -> SystemTime {
    now + DOMAIN_CREATION_SPAN
}

/// When the copy a package import begun at `now` starts lands, so that the revision
/// it recorded becomes the version the package's content is in place at
/// ([`PACKAGE_COPY_SPAN`]). Stored, never slept on.
pub fn package_copy_deadline(now: SystemTime) -> SystemTime {
    now + PACKAGE_COPY_SPAN
}

impl Domain {
    /// A newly created domain. Its id, ARN and endpoint are derived ONCE, here,
    /// and stored: every later read answers with the stored strings.
    ///
    /// `published_at` is the emulator endpoint the create was served at, which
    /// is the address this domain's data plane is published at from now on.
    pub fn create(
        domain_name: String,
        region: &str,
        seq: u64,
        published_at: String,
        config: DomainConfigRecord,
        tags: Vec<Tag>,
        now: SystemTime,
    ) -> Self {
        Self {
            domain_id: domain_id(&domain_name),
            arn: domain_arn(region, &domain_name),
            endpoint: Some(domain_endpoint(&domain_name, region, seq)),
            published_at,
            indexes: BTreeMap::new(),
            domain_name,
            deleted: false,
            upgrade: None,
            changes: Vec::new(),
            config,
            tags,
            created_at: now,
            config_version: FIRST_CONFIG_VERSION,
            last_updated: now,
            active_at: creation_deadline(now),
        }
    }

    /// Record that a config change has begun: the domain moves to `version` and
    /// starts a fresh provisioning span.
    pub fn begin_change(&mut self, version: i32, now: SystemTime) {
        self.config_version = version;
        self.last_updated = now;
        self.active_at = active_deadline(now);
    }

    /// Whether the domain's last change is still provisioning.
    ///
    /// A change is in flight from the instant it was asked for up to and
    /// INCLUDING the instant it falls due, because the call that asks for it
    /// renders the record it has just written at that very instant: that is how
    /// `CreateElasticsearchDomain` reports the creation it started
    /// ([`DOMAIN_CREATION_SPAN`] is zero) and how an in-place change reports
    /// itself, while every report taken after such a call — necessarily at a
    /// later instant — reads whatever the clock owes the record by then.
    ///
    /// A domain this call REMOVED has no change left in flight: its removal
    /// completed within the call, and what it reports from then on is
    /// [`Self::processing_status`]'s `Deleting`.
    pub fn processing(&self, now: SystemTime) -> bool {
        !self.deleted && now <= self.active_at
    }

    /// Whether the domain's own provisioning has FINISHED — the span the create
    /// started has fallen due ([`creation_deadline`]).
    ///
    /// Derived from the very clock that drives `Processing` and
    /// `DomainProcessingStatus`, so the three cannot contradict one another: a
    /// client polling inside that window observes `Creating` and reaches no
    /// cluster behind the endpoint yet.
    ///
    /// Measured from the instant the domain was created and from nothing else: a
    /// later configuration change re-starts `Processing`, but only the create is
    /// a creation, so a domain whose provisioning has finished never goes back
    /// to being provisioned.
    ///
    /// This is NOT `ElasticsearchDomainStatus$Created`, which reports that the
    /// domain RECORD exists and is true from the create's own response on
    /// ([`Self::domain_status`]).
    pub fn provisioned(&self, now: SystemTime) -> bool {
        now > creation_deadline(self.created_at)
    }

    /// The address the control plane PUBLISHES for this domain's data plane —
    /// `ElasticsearchDomainStatus$Endpoint`, "the Elasticsearch domain endpoint
    /// that you use to submit index and search requests".
    ///
    /// It is the address a client of this emulator can REACH the domain at
    /// ([`published_domain_address`]), because a client builds its index and
    /// search requests on the value it is handed: the host AWS names this
    /// endpoint by ([`Self::endpoint`]) resolves nowhere here, so publishing it
    /// would announce a data plane nothing answers at. A record that never
    /// recorded an emulator endpoint falls back to that host rather than to a
    /// path naming no host at all.
    pub fn published_endpoint(&self) -> Option<String> {
        let endpoint = self.endpoint.as_ref()?;
        if self.published_at.is_empty() {
            return Some(endpoint.clone());
        }
        Some(published_domain_address(
            &self.published_at,
            &self.domain_name,
        ))
    }

    /// The domain's modelled processing status — one of
    /// `DOMAIN_PROCESSING_STATUS_TYPE_VALUES`.
    ///
    /// `Creating` is reported for exactly the window the create's provisioning
    /// span covers ([`Self::provisioned`]), and a domain whose provisioning has
    /// finished and which is applying a change is `Modifying`.
    pub fn processing_status(&self, now: SystemTime) -> &'static str {
        if self.deleted {
            "Deleting"
        } else if !self.provisioned(now) {
            "Creating"
        } else if self.processing(now) {
            "Modifying"
        } else {
            "Active"
        }
    }

    /// Whether the domain change that last wrote `option` is still in flight.
    ///
    /// An option is applied BY the domain change that wrote it, so it leaves
    /// `Processing` exactly when that change does: an option whose update
    /// instant is the domain's current change ([`Self::last_updated`]) is part
    /// of that change, and one written by an earlier change has been `Active`
    /// since that change fell due. A change that writes no configuration option
    /// at all — a version upgrade — therefore moves no option's state, and the
    /// option states of a domain can never contradict the domain's own
    /// `Processing`.
    pub fn option_processing<T>(&self, option: &OptionRecord<T>, now: SystemTime) -> bool {
        option.update_date == self.last_updated && self.processing(now)
    }

    /// The modelled state of one option — one of `OPTION_STATE_VALUES`.
    pub fn option_state<T>(&self, option: &OptionRecord<T>, now: SystemTime) -> &'static str {
        if self.option_processing(option, now) {
            "Processing"
        } else {
            "Active"
        }
    }

    /// The `OptionStatus` wrapper for one option, built from what is stored:
    /// that option's own provenance and the state of the change that wrote it.
    pub fn option_status<T>(&self, option: &OptionRecord<T>, now: SystemTime) -> OptionStatus {
        OptionStatus {
            creation_date: datetime_of(option.creation_date),
            update_date: datetime_of(option.update_date),
            update_version: option.update_version,
            state: self.option_state(option, now).to_string(),
            pending_deletion: Some(false),
        }
    }

    /// This domain's entry in `ListDomainNames`.
    ///
    /// `EngineType` follows the release the domain RUNS
    /// ([`Self::running_version`]), so a domain an upgrade has carried onto the
    /// OpenSearch line reports that engine from the instant the upgrade lands — the
    /// same reading the other API surface's domains are listed by.
    pub fn domain_info(&self, now: SystemTime) -> DomainInfo {
        DomainInfo {
            domain_name: Some(self.domain_name.clone()),
            engine_type: Some(
                engine_type_of(self.running_version(now).as_deref()).to_string(),
            ),
        }
    }

    /// The domain's `ElasticsearchDomainStatus`, computed from what is stored.
    pub fn domain_status(&self, now: SystemTime) -> ElasticsearchDomainStatus {
        let config = &self.config;
        ElasticsearchDomainStatus {
            domain_id: self.domain_id.clone(),
            domain_name: self.domain_name.clone(),
            arn: self.arn.clone(),
            // `Created` reports that the domain RECORD has been created, which
            // the create's own response already says: Amazon Elasticsearch
            // Service answers `true` for every stored domain from that response
            // on, and reports how far the cluster behind it has got through
            // `Processing` and `DomainProcessingStatus` instead.
            created: Some(true),
            deleted: Some(self.deleted),
            endpoint: self.published_endpoint(),
            // Only a VPC domain reports per-subnet endpoints, and those are EC2-derived.
            endpoints: None,
            processing: Some(self.processing(now)),
            upgrade_processing: Some(self.upgrade_processing(now)),
            elasticsearch_version: self.running_version(now),
            elasticsearch_cluster_config: config.cluster_config.value.clone(),
            ebs_options: config.ebs_options.as_ref().map(|r| r.value.clone()),
            access_policies: config.access_policies.as_ref().map(|r| r.value.clone()),
            snapshot_options: config.snapshot_options.as_ref().map(|r| r.value.clone()),
            vpc_options: config.vpc_options.as_ref().map(|r| r.value.clone()),
            cognito_options: config.cognito_options.as_ref().map(|r| r.value.clone()),
            encryption_at_rest_options: config
                .encryption_at_rest_options
                .as_ref()
                .map(|r| r.value.clone()),
            node_to_node_encryption_options: config
                .node_to_node_encryption_options
                .as_ref()
                .map(|r| r.value.clone()),
            advanced_options: config
                .advanced_options
                .as_ref()
                .map(|r| r.value.clone().into_iter().collect()),
            log_publishing_options: config
                .log_publishing_options
                .as_ref()
                .map(|r| r.value.clone().into_iter().collect()),
            catalog_options: config.catalog_options.as_ref().map(|r| r.value.clone()),
            // Owned by Start/CancelElasticsearchServiceSoftwareUpdate, which are
            // still scaffolded: no software update has been requested on this domain.
            service_software_options: None,
            domain_endpoint_options: config
                .domain_endpoint_options
                .as_ref()
                .map(|r| r.value.clone()),
            advanced_security_options: config
                .advanced_security_options
                .as_ref()
                .map(|r| r.value.clone()),
            auto_tune_options: config.auto_tune_options.as_ref().map(|record| {
                AutoTuneOptionsOutput {
                    state: Some(
                        auto_tune_state(
                            record.value.desired_state.as_deref(),
                            self.option_processing(record, now),
                        )
                        .to_string(),
                    ),
                    error_message: None,
                }
            }),
            // The domain's most recent configuration change, computed from the record
            // that change wrote (`Domain::changes`). A domain nothing has changed
            // through a change-tracking operation has none to report.
            change_progress_details: self
                .latest_change()
                .map(|change| self.change_progress_details(change, now)),
            domain_processing_status: Some(self.processing_status(now).to_string()),
            modifying_properties: None,
            deployment_strategy_options: config
                .deployment_strategy_options
                .as_ref()
                .map(|r| r.value.clone()),
            automated_snapshot_pause_options: config
                .automated_snapshot_pause_options
                .as_ref()
                .map(|r| automated_snapshot_pause_options(r.value.clone(), now)),
            use_case: config.use_case.as_ref().map(|r| r.value.clone()),
            engine_mode: config.engine_mode.as_ref().map(|r| r.value.clone()),
        }
    }

    /// The domain's `ElasticsearchDomainConfig`: every stored option wrapped in
    /// its own status, built from that option's own provenance.
    pub fn domain_config(&self, now: SystemTime) -> ElasticsearchDomainConfig {
        let config = &self.config;
        ElasticsearchDomainConfig {
            elasticsearch_version: config.elasticsearch_version.as_ref().map(|r| {
                ElasticsearchVersionStatus {
                    // The release the domain RUNS, which an upgrade moves without the
                    // config record being rewritten.
                    options: self
                        .running_version(now)
                        .unwrap_or_else(|| r.value.clone()),
                    status: self.option_status(r, now),
                }
            }),
            elasticsearch_cluster_config: Some(ElasticsearchClusterConfigStatus {
                options: config.cluster_config.value.clone(),
                status: self.option_status(&config.cluster_config, now),
            }),
            ebs_options: config.ebs_options.as_ref().map(|r| EBSOptionsStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            access_policies: config.access_policies.as_ref().map(|r| AccessPoliciesStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            snapshot_options: config.snapshot_options.as_ref().map(|r| SnapshotOptionsStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            vpc_options: config.vpc_options.as_ref().map(|r| VPCDerivedInfoStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            cognito_options: config.cognito_options.as_ref().map(|r| CognitoOptionsStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            encryption_at_rest_options: config.encryption_at_rest_options.as_ref().map(|r| {
                EncryptionAtRestOptionsStatus {
                    options: r.value.clone(),
                    status: self.option_status(r, now),
                }
            }),
            node_to_node_encryption_options: config.node_to_node_encryption_options.as_ref().map(
                |r| NodeToNodeEncryptionOptionsStatus {
                    options: r.value.clone(),
                    status: self.option_status(r, now),
                },
            ),
            advanced_options: config.advanced_options.as_ref().map(|r| AdvancedOptionsStatus {
                options: r.value.clone().into_iter().collect(),
                status: self.option_status(r, now),
            }),
            log_publishing_options: config.log_publishing_options.as_ref().map(|r| {
                LogPublishingOptionsStatus {
                    options: Some(r.value.clone().into_iter().collect()),
                    status: Some(self.option_status(r, now)),
                }
            }),
            catalog_options: config.catalog_options.as_ref().map(|r| CatalogOptionsStatus {
                options: Some(r.value.clone()),
                status: Some(self.option_status(r, now)),
            }),
            domain_endpoint_options: config.domain_endpoint_options.as_ref().map(|r| {
                DomainEndpointOptionsStatus {
                    options: r.value.clone(),
                    status: self.option_status(r, now),
                }
            }),
            advanced_security_options: config.advanced_security_options.as_ref().map(|r| {
                AdvancedSecurityOptionsStatus {
                    options: r.value.clone(),
                    status: self.option_status(r, now),
                }
            }),
            auto_tune_options: config.auto_tune_options.as_ref().map(|r| AutoTuneOptionsStatus {
                options: Some(r.value.clone()),
                status: Some(AutoTuneStatus {
                    creation_date: datetime_of(r.creation_date),
                    update_date: datetime_of(r.update_date),
                    update_version: r.update_version,
                    state: auto_tune_state(
                        r.value.desired_state.as_deref(),
                        self.option_processing(r, now),
                    )
                    .to_string(),
                    error_message: None,
                    pending_deletion: Some(false),
                }),
            }),
            change_progress_details: self
                .latest_change()
                .map(|change| self.change_progress_details(change, now)),
            modifying_properties: None,
            deployment_strategy_options: config.deployment_strategy_options.as_ref().map(|r| {
                DeploymentStrategyOptionsStatus {
                    options: r.value.clone(),
                    status: self.option_status(r, now),
                }
            }),
            automated_snapshot_pause_options: config
                .automated_snapshot_pause_options
                .as_ref()
                .map(|r| AutomatedSnapshotPauseOptionsStatus {
                    options: automated_snapshot_pause_options(r.value.clone(), now),
                    status: self.option_status(r, now),
                }),
            use_case: config.use_case.as_ref().map(|r| UseCaseStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
            engine_mode: config.engine_mode.as_ref().map(|r| EngineModeStatus {
                options: r.value.clone(),
                status: self.option_status(r, now),
            }),
        }
    }
}

/// The Auto-Tune state to report — one of `AUTO_TUNE_STATE_VALUES`.
///
/// While the option is still provisioning the state is the matching
/// `*_IN_PROGRESS` value; once the clock has made it active it is the state the
/// caller asked for.
fn auto_tune_state(desired_state: Option<&str>, processing: bool) -> &'static str {
    match (desired_state, processing) {
        (Some("ENABLED"), true) => "ENABLE_IN_PROGRESS",
        (Some("ENABLED"), false) => "ENABLED",
        (Some("DISABLED"), true) => "DISABLE_IN_PROGRESS",
        _ => "DISABLED",
    }
}

/// The automated-snapshot pause options as reported, with the `PauseState` the
/// stored window and the clock imply — one of `PAUSE_STATE_VALUES`.
fn automated_snapshot_pause_options(
    stored: AutomatedSnapshotPauseRequestOptions,
    now: SystemTime,
) -> AutomatedSnapshotPauseOptions {
    let now_secs = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let started = stored
        .start_time
        .as_ref()
        .is_none_or(|start| now_secs >= start.as_secs_f64());
    let ended = stored
        .end_time
        .as_ref()
        .is_some_and(|end| now_secs >= end.as_secs_f64());
    let state = if !stored.enabled {
        "Disabled"
    } else if !started {
        "Scheduled"
    } else if ended {
        "Completed"
    } else {
        "Active"
    };
    AutomatedSnapshotPauseOptions {
        enabled: stored.enabled,
        start_time: stored.start_time,
        end_time: stored.end_time,
        state: Some(state.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Cross-cluster search connections
// ---------------------------------------------------------------------------

/// `OutboundCrossClusterSearchConnectionStatusCode`'s `VALIDATING`: "The outbound
/// connection request is being validated." The status a connection holds from the
/// instant the create returns until [`VALIDATION_SPAN`] has passed.
pub const CONNECTION_STATUS_VALIDATING: &str = "VALIDATING";

/// `OutboundCrossClusterSearchConnectionStatusCode`'s `PENDING_ACCEPTANCE`:
/// "Outbound connection request is validated and is not yet accepted by destination
/// domain owner" — where a request that passed validation waits for that decision.
pub const CONNECTION_STATUS_PENDING_ACCEPTANCE: &str = "PENDING_ACCEPTANCE";

/// `OutboundCrossClusterSearchConnectionStatusCode`'s `VALIDATION_FAILED`:
/// "Validation failed for the connection request" — where a request naming a domain
/// that does not resolve ends up, since no owner can decide on it.
pub const CONNECTION_STATUS_VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// How long a connection request stays [`CONNECTION_STATUS_VALIDATING`] before the
/// clock settles it on the outcome the create computed.
///
/// The emulator CHOOSES this span: AWS validates a connection request
/// asynchronously, so the create's answer is never the validation's outcome. It is
/// deliberately non-zero, so a caller that reads the connection straight after
/// creating it still observes the modelled `VALIDATING` status. Nothing sleeps for
/// it: the due instant is stored and compared against the clock on each read.
pub const VALIDATION_SPAN: std::time::Duration = std::time::Duration::from_secs(3);

/// How many outbound cross-cluster search connections ONE source domain may hold
/// before the create answers the modelled `LimitExceededException` ("an exception
/// for trying to create more than allowed resources or sub-resources").
///
/// 20 is the service's documented limit on the cross-cluster search connections a
/// domain takes part in. It bounds what one domain can add to the store.
pub const MAX_CONNECTIONS_PER_DOMAIN: usize = 20;

/// A hard ceiling on every stored connection, across every source domain and
/// region.
///
/// [`MAX_CONNECTIONS_PER_DOMAIN`] alone does not bound the store: the source domain
/// is named by the request, so a caller varying it would get a fresh allowance each
/// time. This cap dominates the single growth site instead, and sits at the product
/// of the two documented quotas, so it never clips a caller that stays inside both.
pub const MAX_CONNECTIONS_TOTAL: usize = MAX_CONNECTIONS_PER_DOMAIN * MAX_DOMAINS_TOTAL;

/// The odd multiplier that scrambles a resource counter into its id.
///
/// Multiplication by an odd constant modulo 2^64 is a BIJECTION on `u64`, so two
/// counter values can never render the same id.
const ID_MULTIPLIER: u64 = 0x9e37_79b9_7f4a_7c15;

/// The id an outbound cross-cluster search connection is addressed by.
///
/// `CrossClusterSearchConnectionId` declares no constraint, so what matters is that
/// the id is opaque and that two connections never share one: it is the store's
/// monotonic connection counter scrambled through the bijection described on
/// [`ID_MULTIPLIER`], behind the prefix naming the resource it
/// identifies.
pub fn cross_cluster_connection_id(seq: u64) -> String {
    format!(
        "ccs-{token:016x}",
        token = seq.wrapping_mul(ID_MULTIPLIER)
    )
}

/// A `DomainInformation` reference with the owner and Region it is resolved against
/// filled in.
///
/// A reference naming no `OwnerId` is to a domain of the account making the call,
/// and one naming no `Region` is to a domain in the Region the call was signed for —
/// so the stored record, and every report of it, names the domain in full however
/// little the request said.
pub fn resolved_domain_information(info: DomainInformation, region: &str) -> DomainInformation {
    DomainInformation {
        owner_id: Some(
            info.owner_id
                .unwrap_or_else(|| ::engine::emulator_account_id().to_string()),
        ),
        domain_name: info.domain_name,
        region: Some(info.region.unwrap_or_else(|| region.to_string())),
    }
}

/// One outbound cross-cluster search connection, as stored.
///
/// The record is the single source of truth for every answer about the connection:
/// the create's response and every later read are both [`Self::to_outbound`] of it,
/// so the two cannot disagree. Where the connection is in its lifecycle is COMPUTED
/// from the stored validation outcome and its due instant rather than stored as a
/// mutable status, so no read has to write.
#[derive(Debug, Clone)]
pub struct CrossClusterSearchConnection {
    /// `CrossClusterSearchConnectionId`, unique per connection, so it IS the key the
    /// store holds the record under.
    pub connection_id: String,
    /// The Region the connection itself lives in: the one the create was signed for,
    /// which is the control plane that holds it.
    pub region: String,
    /// `ConnectionAlias`: the name the source domain's owner gave the connection.
    pub connection_alias: String,
    /// The source domain, as [`resolved_domain_information`] recorded it.
    pub source_domain: DomainInformation,
    /// The destination domain, as [`resolved_domain_information`] recorded it.
    pub destination_domain: DomainInformation,
    /// When the clock finishes validating the request.
    pub validated_at: SystemTime,
    /// The status the connection is in once [`Self::validated_at`] has passed: the
    /// outcome the create computed from the domains the request named.
    pub validated_status: String,
    /// `OutboundCrossClusterSearchConnectionStatus$Message` for that outcome, where
    /// there is something to say about it.
    pub validated_message: Option<String>,
}

impl CrossClusterSearchConnection {
    /// Where the connection is in its lifecycle at `now` — one of
    /// `OUTBOUND_CROSS_CLUSTER_SEARCH_CONNECTION_STATUS_CODE_VALUES`. Still being
    /// validated until the clock has made the outcome due.
    pub fn status_code(&self, now: SystemTime) -> &str {
        if now < self.validated_at {
            CONNECTION_STATUS_VALIDATING
        } else {
            &self.validated_status
        }
    }

    /// The verbose information for that status, which a request still being
    /// validated has none of: the outcome's message is only the settled status's.
    pub fn status_message(&self, now: SystemTime) -> Option<String> {
        if now < self.validated_at {
            None
        } else {
            self.validated_message.clone()
        }
    }

    /// This record as the `OutboundCrossClusterSearchConnection` the describe
    /// reports, member for member the projection the create answers with.
    pub fn to_outbound(&self, now: SystemTime) -> OutboundCrossClusterSearchConnection {
        OutboundCrossClusterSearchConnection {
            source_domain_info: Some(self.source_domain.clone()),
            destination_domain_info: Some(self.destination_domain.clone()),
            cross_cluster_search_connection_id: Some(self.connection_id.clone()),
            connection_alias: Some(self.connection_alias.clone()),
            connection_status: Some(OutboundCrossClusterSearchConnectionStatus {
                status_code: Some(self.status_code(now).to_string()),
                message: self.status_message(now),
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Packages
// ---------------------------------------------------------------------------

/// The packages this account holds, as stored — the records every package read
/// is a projection of.
mod package_catalog;
pub use package_catalog::*;

/// The packages the SERVICE publishes, which every account sees beside the ones it
/// created itself — read-only reference data rather than records of this store.
mod published_package_catalog;
pub use published_package_catalog::*;

/// Whether the Amazon S3 object a package's content is imported from can be READ
/// by this service, which is what decides whether a package is minted at all.
pub mod package_source;

// ---------------------------------------------------------------------------
// Package/domain associations
// ---------------------------------------------------------------------------

/// `DomainPackageStatus`'s `ASSOCIATING`: the package is being installed on the
/// domain's nodes. The state an association holds from the instant
/// `AssociatePackage` returns until [`active_deadline`] has passed.
pub const DOMAIN_PACKAGE_STATUS_ASSOCIATING: &str = "ASSOCIATING";

/// `DOMAIN_PACKAGE_STATUS`'s `ACTIVE`: the package is installed and the domain
/// can reference it.
pub const DOMAIN_PACKAGE_STATUS_ACTIVE: &str = "ACTIVE";

/// The message `DeletePackage` refuses a package a domain still holds with.
///
/// The package's content is in place on every domain holding it, so the package
/// cannot be let go of while any of those links stands. The sentence is the
/// service's own fixed text for that condition — it carries no value of the
/// request, naming neither the package nor the domain — and it is the one the
/// 2021-01-01 surface of this service records for the same refusal, a package
/// being ONE resource published through two API versions.
pub const PACKAGE_IN_USE_MESSAGE: &str = "Operation not allowed. Package is in use.";

/// The sentence `DeletePackage` refuses a `PackageID` that resolves to no package of
/// this account with.
///
/// The service treats such an id as a bad input VALUE rather than as a resource that is
/// missing — a package that was deleted leaves no record behind, so there is no state
/// for the call to conflict with and nothing about the request will ever make it
/// succeed — which is why the refusal is the client-input one, `ValidationException` on
/// HTTP 400, and not the conflict-shaped missing-resource one. The wording is the
/// service's fixed text for the condition and has NO variable part: the rejected id is
/// NOT interpolated into it, so two callers naming two absent packages read the same
/// message.
///
/// That CLASS, that status and this wording are RECORDED behaviour of this operation
/// rather than a reading of the model, which declares `ValidationException` (400),
/// `ResourceNotFoundException` (`@httpError(409)`, documented "Gives http status code
/// of 400") and `ConflictException` (409) side by side and so settles none of it. A
/// package is ONE resource of the service published through two API versions, and this
/// is the same class, status and sentence the 2021-01-01 surface answers an
/// unresolvable package id with.
pub const PACKAGE_NOT_FOUND_MESSAGE: &str = "Package not found.";

/// The refusal [`PACKAGE_NOT_FOUND_MESSAGE`] describes, built where every caller of it
/// reaches it, so no two of them can word this condition differently.
pub fn package_not_found() -> ValidationException {
    ValidationException {
        message: Some(PACKAGE_NOT_FOUND_MESSAGE.to_string()),
    }
}

/// How many packages one domain may hold associated with it.
///
/// AWS documents a quota of 100 packages per domain. Enforcing it keeps the
/// association count of one domain bounded by a stated service limit rather
/// than by how many associate calls a caller issues.
pub const MAX_PACKAGES_PER_DOMAIN: usize = 100;

/// A hard ceiling on every stored association, across every region.
///
/// [`MAX_PACKAGES_PER_DOMAIN`] alone does not bound the store: the region comes
/// from the request's own credential scope, so a caller varying it would get a
/// fresh allowance each time. This cap dominates the single growth site
/// instead, and sits well above the per-domain quota, so no domain's allowance
/// is clipped by it.
pub const MAX_ASSOCIATIONS_TOTAL: usize = 10_000;

/// The refusal `AssociatePackage` gives a domain whose service software is not
/// the latest one.
///
/// A domain still provisioning a change has not finished moving onto its
/// service software, so it cannot take a package yet. The sentence pair is the
/// whole message: nothing from the request or the store is interpolated into it.
pub const NOT_ON_LATEST_SOFTWARE_MESSAGE: &str =
    "The domain is not on the latest software version. Upgrade the domain to start using this \
     feature. ";

/// The refusal `AssociatePackage` gives a request that asks for an association
/// the domain already holds in the state the request would put it in.
///
/// Installing a package the domain already has installed asks for no change, and
/// the service refuses that as a conflict with the state the resource is already
/// in rather than reporting a fresh install. The sentence is the service's own
/// fixed text for the condition — it is about the REQUEST rather than about the
/// values it carried, so neither the package nor the domain is interpolated into
/// it.
pub const PACKAGE_ALREADY_IN_DESIRED_STATE: &str = "Package is already in desired state";

/// The key one association is stored under: the region, the package and the
/// domain.
///
/// Region first, so an account's regions stay apart; the package before the
/// domain, so one package's associations are contiguous and in domain-name
/// order, which is the order a list of them is reported in.
pub fn association_key(
    region: &str,
    package_id: &str,
    domain_name: &str,
) -> (String, String, String) {
    (
        region.to_string(),
        package_id.to_string(),
        domain_name.to_string(),
    )
}

/// `ReferencePath` — "the relative path on Amazon ES nodes, which can be used
/// as synonym_path when the package is synonym file" (its own documentation):
/// the package's content is laid down under the nodes' analyzer directory,
/// addressed by the package's own id.
pub fn package_reference_path(package_id: &str) -> String {
    format!("analyzers/{package_id}")
}

/// One package associated with one domain, as stored.
///
/// This record is the single source of truth for the association: the
/// associate's own `DomainPackageDetails` and every later `ListPackagesForDomain`
/// / `ListDomainsForPackage` entry are both [`Self::to_details`] of it. The
/// association's status is COMPUTED from the instant its installation falls
/// due, so reporting it never has to write.
#[derive(Debug, Clone)]
pub struct DomainPackage {
    /// The package being installed, which is half the key the store holds the
    /// record under.
    pub package_id: String,
    /// The domain it is installed on, the other half of that key.
    pub domain_name: String,
    /// The package version the domain picked up when the association was made.
    /// A later `UpdatePackage` mints a new version for the package without
    /// moving the domain onto it, so this is stored rather than read back off
    /// the package.
    pub package_version: String,
    /// When the association last changed — `LastUpdated`, "timestamp of the
    /// most-recent update to the association status".
    pub last_updated: SystemTime,
    /// When the clock finishes installing the package on the domain, i.e. when
    /// the association becomes [`DOMAIN_PACKAGE_STATUS_ACTIVE`].
    pub active_at: SystemTime,
}

impl DomainPackage {
    /// A freshly made association, still being installed.
    pub fn associate(package: &Package, domain_name: String, now: SystemTime) -> Self {
        Self {
            package_id: package.package_id.clone(),
            domain_name,
            package_version: package.current_version().to_string(),
            last_updated: now,
            active_at: active_deadline(now),
        }
    }

    /// Whether the clock has not yet finished installing the package.
    pub fn associating(&self, now: SystemTime) -> bool {
        now < self.active_at
    }

    /// The association's modelled state — one of `DOMAIN_PACKAGE_STATUS_VALUES`.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if self.associating(now) {
            DOMAIN_PACKAGE_STATUS_ASSOCIATING
        } else {
            DOMAIN_PACKAGE_STATUS_ACTIVE
        }
    }

    /// This record as the `DomainPackageDetails` every association operation
    /// reports.
    ///
    /// The package's name and type come from the package record this
    /// association names, so a list of associations and a describe of the
    /// package cannot disagree about them. `ErrorDetails` is "additional
    /// information if the package is in an error state. Null otherwise" (its own
    /// documentation), and a stored association is in no error state.
    pub fn to_details(&self, package: &Package, now: SystemTime) -> DomainPackageDetails {
        DomainPackageDetails {
            package_id: Some(self.package_id.clone()),
            package_name: Some(package.package_name.clone()),
            package_type: Some(package.package_type.clone()),
            last_updated: Some(datetime_of(self.last_updated)),
            domain_name: Some(self.domain_name.clone()),
            domain_package_status: Some(self.status(now).to_string()),
            package_version: Some(self.package_version.clone()),
            reference_path: Some(package_reference_path(&self.package_id)),
            error_details: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Domain tags
// ---------------------------------------------------------------------------

/// How many tags one domain may carry.
///
/// Straight from `AddTags`'s own documentation: "An Elasticsearch domain may
/// have up to 10 tags." It is also this store's bound on the tag set one domain
/// record retains, since neither `TagList` nor `AddTags` declares a length for
/// the boundary validator to enforce.
pub const MAX_TAGS_PER_DOMAIN: usize = 10;

/// `Some(reason)` when ONE call's tag list names more tags than a domain may
/// carry at all.
///
/// A domain holds at most [`MAX_TAGS_PER_DOMAIN`] keys, so a single list naming
/// more than that cannot describe a tag set the service would keep: it is the
/// allowance's own refusal, reached on the request's list alone and therefore
/// before any domain is resolved — which is what keeps the cost of one call
/// bounded by the allowance rather than by how long a list the request carried,
/// since neither `TagList` nor the operations that take one declare a length for
/// the boundary validator to enforce.
///
/// It bounds ONE list, which is the whole stored set on a create
/// (`CreateElasticsearchDomain`'s `TagList` becomes the record's tags) and the
/// submitted half on an `AddTags`, where the handler counts the set the MERGE
/// would leave behind against the same allowance before it lands. Both halves
/// are needed: this one alone would let repeated calls, each inside the
/// allowance, grow a stored record past it.
pub fn oversized_tag_list(count: usize) -> Option<String> {
    (count > MAX_TAGS_PER_DOMAIN).then(|| {
        format!(
            "TagList carries {count} tags, which is more than the \
             {MAX_TAGS_PER_DOMAIN} tags a domain may have"
        )
    })
}

/// Merge `added` into a domain's tag set.
///
/// A key the domain already carries takes the submitted value and a key it does
/// not is appended, so "tag keys must be unique for the Elasticsearch domain"
/// (`Tag$Key`'s own documentation) holds and the set keeps the order its keys
/// were first attached in.
///
/// The keys already held are indexed once, so merging costs one lookup per
/// submitted tag rather than a scan of the whole set per tag.
pub fn merge_tags(tags: &mut Vec<Tag>, added: Vec<Tag>) {
    let mut at: BTreeMap<String, usize> = tags
        .iter()
        .enumerate()
        .map(|(index, tag)| (tag.key.clone(), index))
        .collect();
    for tag in added {
        match at.get(&tag.key).copied() {
            Some(index) => {
                if let Some(held) = tags.get_mut(index) {
                    held.value = tag.value;
                }
            }
            None => {
                at.insert(tag.key.clone(), tags.len());
                tags.push(tag);
            }
        }
    }
}

/// The keys one removal names, indexed once.
///
/// A removal may name any number of keys — nothing documents a limit on
/// `TagKeys`, and naming a key the domain does not carry is not an error — so
/// the list is not refused for its length; it is turned into a set HERE, which
/// the caller does before it locks the store, so the only work done while
/// holding the store is one lookup per tag the domain actually carries.
pub fn tag_keys_to_drop(removed: &[String]) -> BTreeSet<&str> {
    removed.iter().map(String::as_str).collect()
}

/// Drop every tag whose key `dropped` holds, leaving every other key and value
/// as it was.
pub fn remove_tag_keys(tags: &mut Vec<Tag>, dropped: &BTreeSet<&str>) {
    tags.retain(|tag| !dropped.contains(tag.key.as_str()));
}

/// The refusal a tag operation gives an `ARN` that names no domain of this
/// account — one that is not an Elasticsearch domain ARN at all, or one whose
/// domain this store does not hold.
///
/// Wholly fixed text: nothing from the request is interpolated into it.
pub const INVALID_TAG_ARN_MESSAGE: &str = "Invalid ARN. Domain not found.";

/// Per-service state for com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsElasticsearchserviceAmazonelasticsearchservice2015State {
    /// Every live domain, keyed by `(region, domain name)` — the scope the name
    /// is unique in (`DomainName`'s own doc: "unique across the domains owned by
    /// an account within an AWS region"), so the same name in two regions is two
    /// domains. Ordered, so `ListDomainNames` is deterministic.
    pub domains: BTreeMap<(String, String), Domain>,
    /// Monotonic counter feeding generated endpoint suffixes, so each domain
    /// created in a run gets its own.
    pub next_id_seq: u64,
    /// Every outbound cross-cluster search connection, keyed by its
    /// `CrossClusterSearchConnectionId`. Ordered, so the describe reports the same
    /// order twice — which is what lets a pagination token name a place in the set.
    pub connections: BTreeMap<String, CrossClusterSearchConnection>,
    /// Monotonic counter feeding [`Self::mint_connection_id`].
    pub connection_seq: u64,
    /// Every package, keyed by `(region, package id)` — a package is held by the
    /// control plane of the Region its create was signed for. Ordered, so a
    /// describe reports the same order twice, which is what lets a pagination
    /// token name a place in the set.
    pub packages: BTreeMap<(String, String), Package>,
    /// Monotonic counter feeding [`Self::mint_package_id`].
    pub package_seq: u64,
    /// Every package/domain association, keyed by `(region, package id, domain
    /// name)` — see [`association_key`]. Ordered, so both list operations report
    /// the same order twice, which is what lets a pagination token name a place
    /// in the set.
    pub package_associations: BTreeMap<(String, String, String), DomainPackage>,
    /// Monotonic counter feeding [`Self::mint_change_id`], so two configuration
    /// changes of this process never share a `ChangeId`.
    pub change_seq: u64,
}

impl ComAmazonawsElasticsearchserviceAmazonelasticsearchservice2015State {
    /// Hand out the next sequence number.
    pub fn next_seq(&mut self) -> u64 {
        self.next_id_seq += 1;
        self.next_id_seq
    }

    /// Hand out the `ChangeId` of the next configuration change recorded, so two
    /// changes never share one. See [`change_id`].
    pub fn mint_change_id(&mut self) -> String {
        self.change_seq = self.change_seq.wrapping_add(1);
        change_id(self.change_seq)
    }

    /// How many domains the account already holds in `region` — the count the
    /// per-region quota is checked against.
    pub fn domain_count(&self, region: &str) -> usize {
        self.domains
            .keys()
            .filter(|(each, _)| each == region)
            .count()
    }

    /// The domains of one region, in name order.
    pub fn domains_in<'a>(&'a self, region: &'a str) -> impl Iterator<Item = &'a Domain> {
        self.domains
            .iter()
            .filter(move |((each, _), _)| each == region)
            .map(|(_, domain)| domain)
    }

    /// Hand out the id of the next connection created, so two connections never
    /// share one. See [`cross_cluster_connection_id`].
    pub fn mint_connection_id(&mut self) -> String {
        self.connection_seq = self.connection_seq.wrapping_add(1);
        cross_cluster_connection_id(self.connection_seq)
    }

    /// Whether the domain a `DomainInformation` reference names is one this store
    /// holds — what a connection request is validated against.
    ///
    /// A reference is resolved against the registry this emulator serves, which
    /// holds one account's domains keyed by Region and name, so it is the Region and
    /// the NAME that resolve; the `OwnerId` a request names is recorded with the
    /// reference rather than resolved, since no other account's domains are here to
    /// resolve it against.
    pub fn holds_referenced_domain(&self, reference: &DomainInformation) -> bool {
        reference.region.as_ref().is_some_and(|region| {
            self.domains
                .contains_key(&domain_key(region, &reference.domain_name))
        })
    }

    /// The connections of one Region, in connection-id order: a connection lives in
    /// the Region its create was signed for, so that is the scope a describe reports.
    pub fn connections_in<'a>(
        &'a self,
        region: &'a str,
    ) -> impl Iterator<Item = &'a CrossClusterSearchConnection> {
        self.connections
            .values()
            .filter(move |connection| connection.region == region)
    }

    /// How many connections one source domain already holds — the count the
    /// per-domain quota is checked against.
    pub fn connection_count_from(&self, region: &str, source_domain_name: &str) -> usize {
        self.connections_in(region)
            .filter(|connection| connection.source_domain.domain_name == source_domain_name)
            .count()
    }

    /// Hand out the id of the next package created, so two packages never share
    /// one. See [`package_id`].
    pub fn mint_package_id(&mut self) -> String {
        self.package_seq = self.package_seq.wrapping_add(1);
        package_id(self.package_seq)
    }

    /// The packages of one Region, in package-id order.
    pub fn packages_in<'a>(&'a self, region: &'a str) -> impl Iterator<Item = &'a Package> {
        self.packages
            .iter()
            .filter(move |((each, _), _)| each == region)
            .map(|(_, package)| package)
    }

    /// Every package VISIBLE in one Region: the packages the SERVICE publishes
    /// ([`published_packages`]), in the order its catalog publishes them, and then
    /// the packages this account created in that Region, in package-id order.
    ///
    /// This is the set the package reads report and resolve an id against —
    /// `DescribePackages` describes "all packages available to Amazon ES", not
    /// only the ones a caller created. The published entries are projected from
    /// the read-only catalog on each call rather than inserted into the store, so
    /// reporting them writes nothing and they are the same in every Region, while
    /// an account's own package is held by the Region its create was signed for.
    /// The SERVICE's catalog decides the order its own packages are reported in and the
    /// account's follow it in the store's own order, so the merged set is order-stable:
    /// two calls report the same order and a pagination token names a place in it.
    pub fn visible_packages(&self, region: &str) -> Vec<Package> {
        let mut visible = published_packages();
        visible.extend(self.packages_in(region).cloned());
        visible
    }

    /// The visible package of one Region carrying `package_id` — the record this
    /// account's create wrote there, else one the service publishes, and `None`
    /// for an id neither set holds.
    pub fn visible_package(&self, region: &str, package_id: &str) -> Option<Package> {
        self.packages
            .get(&package_key(region, package_id))
            .cloned()
            .or_else(|| published_package(package_id))
    }

    /// The package of `region` carrying `package_name`, if the store holds one:
    /// a package name is unique among the packages of one Region, so this is
    /// what a create checks before minting another.
    pub fn package_named<'a>(&'a self, region: &'a str, package_name: &str) -> Option<&'a Package> {
        self.packages_in(region)
            .find(|package| package.package_name == package_name)
    }

    /// Whether any domain of `region` still holds the package `package_id`.
    ///
    /// A package whose content is in place on a domain cannot be let go of while
    /// that link stands, so this is what the delete is judged by. Answered off
    /// the association records rather than off the package, so an id naming no
    /// package of the account is held by no domain either.
    pub fn package_is_associated(&self, region: &str, package_id: &str) -> bool {
        self.domains_of_package(region, package_id).next().is_some()
    }

    /// Take the package `region` holds under `package_id` OUT of the store and
    /// answer the record removed, or `None` for an id that Region holds no
    /// package under.
    ///
    /// The removal is what makes the delete complete when its call returns: no
    /// later read reports the package, and its name and the slot it counted
    /// against the store's bound are free at once. A package the SERVICE
    /// publishes is held in no store ([`published_packages`]), so no id of the
    /// published catalog removes anything here.
    pub fn remove_package(&mut self, region: &str, package_id: &str) -> Option<Package> {
        self.packages.remove(&package_key(region, package_id))
    }

    /// The domain the ARN names, if this store holds one.
    ///
    /// The tag operations address a domain by the ARN a create reported, and
    /// that ARN names its own Region, so the lookup is NOT scoped to the
    /// Region the call was signed for.
    pub fn domain_by_arn(&self, arn: &str) -> Option<&Domain> {
        self.domains.values().find(|domain| domain.arn == arn)
    }

    /// The same domain, to write its tag set through.
    pub fn domain_by_arn_mut(&mut self, arn: &str) -> Option<&mut Domain> {
        self.domains.values_mut().find(|domain| domain.arn == arn)
    }

    /// The associations of one domain, in package-id order.
    pub fn packages_of_domain<'a>(
        &'a self,
        region: &'a str,
        domain_name: &'a str,
    ) -> impl Iterator<Item = &'a DomainPackage> {
        self.package_associations
            .iter()
            .filter(move |((each, _, _), association)| {
                each == region && association.domain_name == domain_name
            })
            .map(|(_, association)| association)
    }

    /// The associations of one package, in domain-name order.
    pub fn domains_of_package<'a>(
        &'a self,
        region: &'a str,
        package_id: &'a str,
    ) -> impl Iterator<Item = &'a DomainPackage> {
        self.package_associations
            .iter()
            .filter(move |((each, package, _), _)| each == region && package == package_id)
            .map(|(_, association)| association)
    }

    /// One association as the `DomainPackageDetails` every association
    /// operation reports, or `None` when the package it names is no longer
    /// visible in that Region.
    pub fn association_details(
        &self,
        region: &str,
        association: &DomainPackage,
        now: SystemTime,
    ) -> Option<DomainPackageDetails> {
        self.visible_package(region, &association.package_id)
            .map(|package| association.to_details(&package, now))
    }
}

/// What a handler answers when [`service_state`] cannot reach this service's store.
///
/// Only reachable when the service is mounted on an engine that is not the shared
/// [`::engine::InMemoryEngine`] — the router never does that. It is the scaffold's
/// 501 rather than a 5xx because there is nothing to retry: no engine of this
/// process will ever serve the call. An operation whose model declares a server
/// error answers with THAT instead.
pub fn state_unavailable<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::NotImplemented(crate::scaffolded::NotImplemented {
        message: "the Elasticsearch emulator's state store is not reachable from this engine"
            .to_string(),
    })
}

/// The message a `NextToken` that names no place in the set being paginated is
/// refused with, wherever an operation refuses one: an operation that models
/// `InvalidPaginationTokenException` carries it in that shape, and one that
/// models only `ValidationException` carries the same text in that one.
pub fn invalid_pagination_token_message(token: &str) -> String {
    format!("Invalid pagination token: {token}")
}

/// `InvalidPaginationTokenException` for a `NextToken` that names no place in the
/// set being paginated.
pub fn invalid_pagination_token(token: &str) -> InvalidPaginationTokenException {
    InvalidPaginationTokenException {
        message: Some(invalid_pagination_token_message(token)),
    }
}

/// The largest page a paginated operation of this service answers with, and the
/// page size a request that asks for none gets: this model's `MaxResults` is
/// `@range(max: 100)` and its documentation gives 100 as the unspecified case.
pub const MAX_PAGE: usize = 100;

/// Where the page a `NextToken` names starts: the position, in the set being
/// paginated, of the item the token names — 0 when the request carries no token,
/// and `None` when the token names no item of THAT set (one this service never
/// minted, or one carried over to a request with different filters), which is
/// what each operation refuses in the shape its own model declares.
///
/// A token names a PLACE in the set rather than an offset, so paging resumes
/// where the last page ended even though a later create may have grown the set.
pub fn page_start<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    token: Option<&str>,
) -> Option<usize> {
    match token {
        None => Some(0),
        Some(token) => ids.into_iter().position(|id| id == token),
    }
}

/// Where a page of `max_results` items starting at `start` ends, in a set of
/// `len` items.
///
/// The model defaults `MaxResults` to 0, so a request that asks for no
/// particular page size gets the whole page rather than none; the member
/// declares no minimum, so a negative value also reaches here, and it names no
/// page size either, so it is answered the same way rather than refused.
pub fn page_end(start: usize, max_results: i32, len: usize) -> usize {
    let size = match usize::try_from(max_results) {
        Ok(0) | Err(_) => MAX_PAGE,
        Ok(size) => size.min(MAX_PAGE),
    };
    start.saturating_add(size).min(len)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsElasticsearchserviceAmazonelasticsearchservice2015State>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsElasticsearchserviceAmazonelasticsearchservice2015State>)
}

#[cfg(test)]
mod creation_clock_tests {
    use std::time::Duration;

    use super::*;

    /// A stored domain created at `created_at`, with the cluster config every
    /// domain has and nothing else: what the creation clock is read from is the
    /// instant the create ran, not the options it carried.
    fn domain_created_at(created_at: SystemTime) -> Domain {
        Domain::create(
            "creation-clock".to_string(),
            DEFAULT_REGION,
            1,
            "localhost:9297".to_string(),
            DomainConfigRecord::new(ElasticsearchClusterConfig::default(), created_at),
            Vec::new(),
            created_at,
        )
    }

    /// An instant far from both ends of the clock's range, so a case may read
    /// before and long after it.
    fn create_instant() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// RULE: the creation is owed to the clock from the instant the create
    /// answers, so the create's OWN rendering — taken at that instant — reports
    /// the creation in flight, and every report taken after it reports a settled
    /// domain: `Created=true`, `Processing=false`, `DomainProcessingStatus`
    /// `Active`, with the endpoint the record published.
    ///
    /// The rows span the clock either side of that instant: the instant itself,
    /// the smallest step past it a clock can give, and steps of every order of
    /// magnitude a later call can land at.
    #[test]
    fn a_created_domain_is_settled_for_every_report_taken_after_the_create() {
        let created_at = create_instant();
        let cases: &[(&str, Duration, bool)] = &[
            ("the instant the create returns", Duration::ZERO, false),
            ("one nanosecond past the create", Duration::from_nanos(1), true),
            ("one microsecond past the create", Duration::from_micros(1), true),
            ("one millisecond past the create", Duration::from_millis(1), true),
            ("a second past the create", Duration::from_secs(1), true),
            ("a day past the create", Duration::from_secs(24 * 60 * 60), true),
        ];
        for (case, elapsed, expected) in cases {
            let domain = domain_created_at(created_at);
            let now = created_at + *elapsed;
            let provisioned = domain.provisioned(now);
            assert_eq!(
                provisioned, *expected,
                "case {case:?}: expected the provisioning to have finished: {expected}, got \
                 {provisioned}"
            );
            let status = domain.domain_status(now);
            assert_eq!(
                status.created,
                Some(true),
                "case {case:?}: a stored domain reports Created=true, got {:?}",
                status.created
            );
            assert_eq!(
                status.processing,
                Some(!provisioned),
                "case {case:?}: a domain being created is Processing and a settled one is not, \
                 got {:?}",
                status.processing
            );
            assert_eq!(
                status.domain_processing_status.as_deref(),
                Some(if provisioned { "Active" } else { "Creating" }),
                "case {case:?}: expected the processing status the clock owes, got {:?}",
                status.domain_processing_status
            );
            assert_eq!(
                domain.option_state(&domain.config.cluster_config, now),
                if provisioned { "Active" } else { "Processing" },
                "case {case:?}: an option the create stored moves with the create, got {:?}",
                domain.option_state(&domain.config.cluster_config, now)
            );
            assert!(
                status.endpoint.is_some(),
                "case {case:?}: the domain reports the endpoint it published, got {:?}",
                status.endpoint
            );
            // The cluster behind that endpoint is up exactly when the creation
            // is complete, so a client handed a settled reading reaches a
            // cluster.
            assert_eq!(
                domain.cluster_exists(now),
                provisioned,
                "case {case:?}: the cluster is up exactly when the creation has finished"
            );
            let mut removed = domain.clone();
            removed.deleted = true;
            assert!(
                !removed.cluster_exists(now),
                "case {case:?}: a removed domain has no cluster behind its endpoint"
            );
        }
    }

    /// RULE: only the create is a creation — a later configuration change
    /// re-opens `Processing` for its own span but never puts a created domain
    /// back to being created, and `Created` stands for the record throughout.
    ///
    /// The rows span when the change begins relative to the create and how far
    /// past that change's own deadline the read falls.
    #[test]
    fn a_later_change_never_moves_the_creation_status() {
        let created_at = create_instant();
        let span = PROVISIONING_SPAN;
        let cases: &[(&str, Duration, Duration)] = &[
            ("a change begun at the create's own instant", Duration::ZERO, Duration::ZERO),
            (
                "a change begun at that instant, read while it provisions",
                Duration::ZERO,
                span / 2,
            ),
            ("a change begun a millisecond later", Duration::from_millis(1), Duration::ZERO),
            ("a change begun a day later", Duration::from_secs(24 * 60 * 60), span / 2),
            (
                "a change begun a day later, read once it has settled",
                Duration::from_secs(24 * 60 * 60),
                span + Duration::from_nanos(1),
            ),
        ];
        for (case, begun_after, read_after_change) in cases {
            let mut domain = domain_created_at(created_at);
            let begun_at = created_at + *begun_after;
            domain.begin_change(domain.config_version + 1, begun_at);
            let now = begun_at + *read_after_change;
            // The creation deadline is the create's own and is unmoved by the
            // change: whether the creation is complete is decided by it alone.
            let expected = now > created_at;
            let provisioned = domain.provisioned(now);
            assert_eq!(
                provisioned, expected,
                "case {case:?}: expected the create's own clock to say {expected}, \
                 got {provisioned}"
            );
            let status = domain.processing_status(now);
            assert_eq!(
                provisioned,
                status != "Creating",
                "case {case:?}: provisioned={provisioned} must not co-occur with \
                 DomainProcessingStatus={status:?}"
            );
            assert_eq!(
                domain.processing(now),
                now <= begun_at + span,
                "case {case:?}: an in-place change is in flight until its own deadline falls \
                 due, got DomainProcessingStatus={status:?}"
            );
            assert_eq!(
                domain.domain_status(now).created,
                Some(true),
                "case {case:?}: a stored domain reports Created=true throughout"
            );
        }
    }

    /// RULE: an option is applied by the domain change that WROTE it, so its
    /// state follows that change — an option the change in flight wrote is
    /// `Processing`, one an earlier change wrote is `Active`, and a change that
    /// writes no option at all moves no option's state.
    #[test]
    fn an_option_follows_the_change_that_wrote_it() {
        let created_at = create_instant();
        let mut domain = domain_created_at(created_at);
        // An option the CREATE stored, beside the cluster config every domain has.
        apply_option(
            &mut domain.config.ebs_options,
            Some(EBSOptions::default()),
            created_at,
            FIRST_CONFIG_VERSION,
        );

        // A later change rewrites one of the two options and leaves the other.
        let changed_at = created_at + Duration::from_secs(1);
        let version = domain.config_version + 1;
        domain.begin_change(version, changed_at);
        apply_option(
            &mut domain.config.ebs_options,
            Some(EBSOptions::default()),
            changed_at,
            version,
        );

        // Rows: where the read falls relative to that change's deadline.
        let cases: &[(&str, Duration, &str, &str)] = &[
            ("the change's own instant", Duration::ZERO, "Processing", "Active"),
            ("inside the change's window", PROVISIONING_SPAN / 2, "Processing", "Active"),
            (
                "past the change's deadline",
                PROVISIONING_SPAN + Duration::from_nanos(1),
                "Active",
                "Active",
            ),
        ];
        for (case, elapsed, rewritten, untouched) in cases {
            let now = changed_at + *elapsed;
            let ebs = domain
                .config
                .ebs_options
                .as_ref()
                .expect("the create stored EBS options");
            assert_eq!(
                domain.option_state(ebs, now),
                *rewritten,
                "case {case:?}: the option the change rewrote must report {rewritten}, got {:?}",
                domain.option_state(ebs, now)
            );
            assert_eq!(
                domain.option_state(&domain.config.cluster_config, now),
                *untouched,
                "case {case:?}: an option an earlier change wrote must report {untouched}, got \
                 {:?}",
                domain.option_state(&domain.config.cluster_config, now)
            );
        }

        // A change that writes NO option — what an upgrade records — leaves every
        // option where it was, however far inside its window the read falls.
        let upgraded_at = changed_at + Duration::from_secs(60);
        domain.last_updated = upgraded_at;
        domain.active_at = active_deadline(upgraded_at);
        for (case, elapsed) in [
            ("the upgrade's own instant", Duration::ZERO),
            ("inside the upgrade's window", PROVISIONING_SPAN / 2),
        ] {
            let now = upgraded_at + elapsed;
            assert!(
                domain.processing(now),
                "case {case:?}: the domain itself reports the change in flight"
            );
            assert_eq!(
                domain.option_state(&domain.config.cluster_config, now),
                "Active",
                "case {case:?}: a change that wrote no option leaves every option Active, got \
                 {:?}",
                domain.option_state(&domain.config.cluster_config, now)
            );
        }
    }
}
