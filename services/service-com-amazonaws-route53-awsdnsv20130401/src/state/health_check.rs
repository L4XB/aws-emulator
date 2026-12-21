// SPDX-License-Identifier: CC0-1.0

//! The HEALTH CHECK an account holds: the record the service stores for one, the rules
//! its `HealthCheckConfig` has to hold together under, and the sentences a configuration
//! that does not is refused with.
//!
//! `HealthCheckConfig`'s members are conditional on its `Type`, and the model constrains
//! each member on its own, so the rules that RELATE them live here rather than in either
//! of the operations that persist a configuration — the create that stores one and the
//! update that replaces one ask the same question of the configuration they would leave
//! behind, and word the refusal the same way.

use super::*;

/// A health check of the account's, as `GetHealthCheck` reports it.
///
/// The configuration is held as the modelled `HealthCheckConfig`, with the
/// defaults the service fills in already applied (see
/// [`health_check_config_with_defaults`]), so the create that persisted it and
/// every later read report the same configuration.
///
/// Beside the configuration sits the periodic ASSESSMENT of the thing it
/// describes ([`StoredHealthCheck::evaluation`]): a health check is not only a
/// record, it is evaluated, and that assessment is what
/// [`health_check_status`] publishes as the health check's CloudWatch series.
#[derive(Debug, Clone)]
pub struct StoredHealthCheck {
    /// The health check id, which is also this record's key in
    /// [`ComAmazonawsRoute53Awsdnsv20130401State::health_checks`].
    pub id: String,
    /// The `CallerReference` the health check was created with.
    pub caller_reference: String,
    /// The health check's configuration, as the service holds it.
    pub config: HealthCheckConfig,
    /// The `HealthCheckVersion`, starting at [`FIRST_HEALTH_CHECK_VERSION`].
    pub version: i64,
    /// When the health check was created, in milliseconds since the Unix epoch:
    /// the instant Route 53's checkers started checking its endpoint, and so the
    /// base of the probe cadence [`StoredHealthCheck::last_checked_at_millis`]
    /// reports a `CheckedTime` from.
    pub created_at_millis: i64,
    /// The tags on this health check, keyed by tag key so one key carries one
    /// value (`ChangeTagsForResource`).
    pub tags: BTreeMap<String, String>,
    /// This health check's periodic assessment, or `None` for a type that has no
    /// probe schedule at all; see
    /// [`health_check_status::HealthCheckEvaluation`].
    pub evaluation: Option<health_check_status::HealthCheckEvaluation>,
    /// What the LATEST probe of this health check's endpoint observed, or `None`
    /// when no probe of it has been made yet — a check whose type probes no
    /// endpoint, or one whose checks are disabled, so "Route 53 stops submitting
    /// requests to your application, server, or other resource".
    ///
    /// This is the single-probe observation the checkers report
    /// ([`StoredHealthCheck::reported_status`]); the probe that produced it is
    /// also the observation the aggregate assessment beside it was folded from,
    /// so the two planes of the API describe one endpoint rather than two.
    pub last_probe: Option<endpoint_probe::ProbeReport>,
    /// The COPY of its CloudWatch alarm's settings this health check carries, or
    /// `None` for a check that monitors no alarm this emulator can describe.
    ///
    /// Route 53 copies the alarm's comparison operator, threshold, evaluation
    /// periods, period, statistic, metric name and namespace when the health check
    /// is configured with the alarm, and KEEPS that copy when the alarm itself is
    /// changed; only configuring the check with the alarm again — an
    /// `UpdateHealthCheck` naming it — takes the alarm's settings as they are then.
    /// So the copy is taken on those two write paths ([`monitored_alarm`] reads it
    /// out of CloudWatch's own store, with this service's guard released) and every
    /// read of the health check reports it from here.
    pub monitored_alarm: Option<CloudWatchAlarmConfiguration>,
}

impl StoredHealthCheck {
    /// The modelled `HealthCheck` for this record, reporting the copy of its
    /// CloudWatch alarm's settings this record holds
    /// ([`StoredHealthCheck::monitored_alarm`], taken when the check was configured
    /// with that alarm).
    ///
    /// The ONE projection every health-check response is built from, so a create
    /// and a later read cannot report one health check differently.
    pub fn to_health_check(&self) -> HealthCheck {
        HealthCheck {
            id: self.id.clone(),
            caller_reference: self.caller_reference.clone(),
            // `LinkedService` is "If the health check was created by another
            // service, the service that created the health check": a health
            // check this API created for the account was created by no other
            // service, so the member is absent.
            linked_service: None,
            health_check_config: self.config.clone(),
            health_check_version: self.version,
            // The alarm's settings were COPIED onto this health check when it was
            // configured with the alarm, so a read reports the copy and reaches
            // CloudWatch's store not at all: an alarm retuned since then has not
            // changed what this health check evaluates (see [`monitored_alarm`]).
            cloud_watch_alarm_configuration: self.monitored_alarm.clone(),
        }
    }

    /// This health check's tags as the modelled `Tag` list.
    pub fn to_tag_list(&self) -> Vec<Tag> {
        tags_to_list(&self.tags)
    }

    /// The status Route 53 reports for this health check right now, or `None`
    /// when nothing assesses it (a type with no probe schedule).
    ///
    /// This is the AGGREGATE assessment — the debounced one
    /// [`health_check_status`] publishes as the check's CloudWatch series — and
    /// not the single-probe observation one checker reports
    /// ([`StoredHealthCheck::reported_status`]), which is a different plane of
    /// the API.
    ///
    /// The assessment, then the two members that override it: `Disabled` first
    /// ("After you disable a health check, Route 53 considers the status of the
    /// health check to always be healthy"), `Inverted` after it ("whether you
    /// want Amazon Route 53 to invert the status of a health check") — the order
    /// the `Disabled` documentation implies when it tells a caller to "change the
    /// value of Inverted" to stop traffic reaching a disabled check's resource.
    pub fn reported_healthy(&self) -> Option<bool> {
        let assessed = self.evaluation.as_ref()?.is_healthy();
        let base = self.config.disabled == Some(true) || assessed;
        Some(if self.config.inverted == Some(true) {
            !base
        } else {
            base
        })
    }

    /// Whether Route 53's health checkers are checking this health check's
    /// endpoint at all.
    ///
    /// Two conditions, both from the model. The type: only the types that probe
    /// an endpoint ([`ENDPOINT_HEALTH_CHECK_TYPES`]) have an endpoint for a
    /// checker to report about — the others read a CloudWatch alarm, combine
    /// child health checks or follow a routing control, and
    /// `HealthCheckObservations` is "one HealthCheckObservation element for each
    /// Amazon Route 53 health checker that is reporting a status about the
    /// health check endpoint". And `Disabled`: "Route 53 stops submitting
    /// requests to your application, server, or other resource", so a disabled
    /// check has no checker reporting on it either.
    pub fn endpoint_is_being_checked(&self) -> bool {
        ENDPOINT_HEALTH_CHECK_TYPES.contains(&self.config.r#type.as_str())
            && !self.config.disabled.unwrap_or(false)
    }

    /// The health-checking Regions this health check is checked from, in the
    /// modelled `HealthCheckRegion` order.
    ///
    /// `HealthCheckConfig$Regions` is "one Region element for each region from
    /// which you want Amazon Route 53 health checkers to check the specified
    /// endpoint", and "if you don't specify any regions, Route 53 health
    /// checkers automatically performs checks from all of the regions that are
    /// listed under Valid Values" — the `HealthCheckRegion` values. Ordering by
    /// that value list rather than by the request keeps two reads of one health
    /// check in the same order, and drops a Region the enum does not carry.
    pub fn checker_regions(&self) -> Vec<&'static str> {
        checker_regions_of(&self.config)
    }

    /// The instant of the most recent probe of this health check's endpoint, in
    /// milliseconds since the Unix epoch.
    ///
    /// The checkers probe the endpoint every `RequestInterval` seconds from the
    /// moment the health check was created, so the probe a read reports is the
    /// last one that interval has come round for — DERIVED from the clock, so
    /// reading the status neither starts a probe nor moves one on, and two reads
    /// inside one interval report the same `CheckedTime`.
    pub fn last_checked_at_millis(&self, now_millis: i64) -> i64 {
        let seconds = self
            .config
            .request_interval
            .unwrap_or(DEFAULT_REQUEST_INTERVAL)
            .max(1);
        let interval = i64::from(seconds) * MILLIS_PER_SECOND;
        let elapsed = now_millis.saturating_sub(self.created_at_millis).max(0);
        self.created_at_millis + (elapsed / interval) * interval
    }

    /// What one health checker reports about this health check's endpoint, or
    /// `None` when no probe of it has been made.
    ///
    /// The description of the LATEST probe
    /// ([`endpoint_probe::probe`]): the criterion the check's `Type` sets, applied
    /// to what that probe observed — a connection for a `TCP` check, the answer
    /// for the types that send a request, and the answer's body for the types that
    /// search it for `SearchString`. So the description follows the ENDPOINT: a
    /// body that stops carrying the string a string-match check searches for turns
    /// every checker's `Success: ` into a `Failure: ` with the stored
    /// configuration and the `HealthCheckVersion` untouched, which is what a
    /// health check exists to report.
    ///
    /// Reading it is a pure read: the probe behind it was made by the checker
    /// clock, on the cadence the stored due instants set
    /// ([`health_check_status::drive_health_check_metrics`]), so what a caller is
    /// told does not depend on whether anybody called.
    pub fn reported_status(&self) -> Option<&str> {
        self.last_probe.as_ref().map(|probe| probe.status.as_str())
    }

    /// The modelled `HealthCheckObservation` list `GetHealthCheckStatus`
    /// reports: one observation per health checker checking this endpoint, or
    /// none when nothing is checking it (see
    /// [`StoredHealthCheck::endpoint_is_being_checked`]) or when no probe of it
    /// has been made yet — a checker with nothing observed reports nothing rather
    /// than a status no probe stands behind.
    pub fn to_health_check_observations(&self, now_millis: i64) -> Vec<HealthCheckObservation> {
        if !self.endpoint_is_being_checked() {
            return Vec::new();
        }
        let Some(status) = self.reported_status() else {
            return Vec::new();
        };
        let report = StatusReport {
            status: Some(status.to_string()),
            checked_time: Some(::aws_smithy_types::DateTime::from_millis(
                self.last_checked_at_millis(now_millis),
            )),
        };
        self.checker_regions()
            .into_iter()
            .map(|region| HealthCheckObservation {
                region: Some(region.to_string()),
                ip_address: checker_address(region),
                status_report: Some(report.clone()),
            })
            .collect()
    }

    /// The modelled `HealthCheckObservation` list
    /// `GetHealthCheckLastFailureReason` reports: "one Observation element for
    /// each Amazon Route 53 health checker that is reporting a last failure
    /// reason".
    ///
    /// Read out of the SAME observations `GetHealthCheckStatus` reports
    /// ([`StoredHealthCheck::to_health_check_observations`]), kept to the
    /// checkers whose latest observation is a failure
    /// ([`STATUS_FAILURE_PREFIX`]) — so the two readers of a health check's
    /// status cannot disagree about what one checker observed, and a checker with
    /// nothing to report about a failure is absent rather than reported with an
    /// empty reason. A health check none of whose checkers has observed a failure
    /// therefore has no observation to report at all, which is also what the
    /// operation answers for a check nothing is checking.
    pub fn to_last_failure_observations(&self, now_millis: i64) -> Vec<HealthCheckObservation> {
        self.to_health_check_observations(now_millis)
            .into_iter()
            .filter(|observation| {
                observation
                    .status_report
                    .as_ref()
                    .and_then(|report| report.status.as_deref())
                    .is_some_and(|status| status.starts_with(STATUS_FAILURE_PREFIX))
            })
            .collect()
    }
}

/// Milliseconds in a second, for the `RequestInterval` (seconds) a probe cadence
/// is computed from.
const MILLIS_PER_SECOND: i64 = 1_000;

/// What a health checker reports for an endpoint that answered the request an
/// `HTTP`, `HTTPS`, `HTTP_STR_MATCH` or `HTTPS_STR_MATCH` check sends it with the
/// lowest status those types accept.
///
/// `StatusReport$Status` is "a description of the status of the health check
/// endpoint as reported by one of the Amazon Route 53 health checkers" — free
/// text the model constrains in no way — and Route 53 writes such a description
/// as a sentence that opens with `Success: ` or `Failure: ` and names what the
/// checker observed. The description of ANY answer is built from the status the
/// endpoint gave ([`endpoint_probe`]); this is that description for a `200`.
pub const STATUS_HTTP_OK: &str = "Success: HTTP Status Code 200, OK";

/// What a health checker reports for an endpoint that accepted the connection a
/// `TCP` check opens.
pub const STATUS_TCP_CONNECTION_ESTABLISHED: &str = "Success: TCP connection established";

/// What a checker's `StatusReport$Status` opens with when the probe it describes
/// PASSED its type's criterion.
pub const STATUS_SUCCESS_PREFIX: &str = "Success: ";

/// What a checker's `StatusReport$Status` opens with when the probe it describes
/// FAILED, as opposed to the [`STATUS_SUCCESS_PREFIX`] of one that did not.
///
/// The one place that distinction is drawn, so the reader of a check's last
/// failure reason ([`StoredHealthCheck::to_last_failure_observations`]) and the
/// reader of its current status describe one probe the same way.
pub const STATUS_FAILURE_PREFIX: &str = "Failure: ";

/// The health-checking Regions a health check whose configuration is `config` is
/// checked from, in the modelled `HealthCheckRegion` order — the one reading of
/// that rule, which both a stored check's own report
/// ([`StoredHealthCheck::checker_regions`]) and the probe plane that has only a
/// configuration in hand ([`endpoint_probe`]) ask.
///
/// `HealthCheckConfig$Regions` is "one Region element for each region from which
/// you want Amazon Route 53 health checkers to check the specified endpoint",
/// and "if you don't specify any regions, Route 53 health checkers automatically
/// performs checks from all of the regions that are listed under Valid Values" —
/// the `HealthCheckRegion` values. Ordering by that value list rather than by the
/// request keeps two reads of one health check in the same order, and drops a
/// Region the enum does not carry.
pub fn checker_regions_of(config: &HealthCheckConfig) -> Vec<&'static str> {
    let requested = config.regions.as_deref().unwrap_or(&[]);
    HEALTH_CHECK_REGION_VALUES
        .iter()
        .copied()
        .filter(|region| requested.is_empty() || requested.iter().any(|asked| asked == region))
        .collect()
}

/// The address the health checker in `region` reports from, when `region` is one
/// the service checks from.
///
/// `HealthCheckObservation$IPAddress` is "the IP address of the Amazon Route 53
/// health checker that provided the failure reason in StatusReport", and the
/// published table of health-checking blocks ([`CHECKER_IP_RANGES`]) says which
/// blocks the checks come from but not which block belongs to which Region. So
/// the pairing is this emulator's own: the Regions in the modelled
/// `HealthCheckRegion` order each take one block in the order
/// [`checker_ip_ranges`] reports them, and the checker's address is the first
/// address inside that block. It is a function of those two tables alone, so
/// every read of one health check reports the same checker address, and every
/// address it reports is inside a block `GetCheckerIpRanges` publishes.
///
/// It is also the address the checker's own PROBE of the endpoint is made FROM
/// ([`endpoint_probe::probe_target`]): the address a checker reports under is the
/// address its request arrives from, which is what lets an endpoint admit the
/// published checker blocks and nobody else and still be checked.
pub fn checker_address(region: &str) -> Option<String> {
    let position = HEALTH_CHECK_REGION_VALUES
        .iter()
        .position(|value| *value == region)?;
    let blocks = checker_ip_ranges();
    if blocks.is_empty() {
        return None;
    }
    first_address_in(&blocks[position % blocks.len()])
}

/// The first address inside an `a.b.c.d/nn` block: the one after its network
/// address, which is the first an interface in the block can carry — except in a
/// block that has no host bits to spare, where the single address the block
/// names IS that address.
fn first_address_in(cidr: &str) -> Option<String> {
    let (address, prefix) = cidr.split_once('/')?;
    let network = address.parse::<Ipv4Addr>().ok()?;
    let prefix: u8 = prefix.parse().ok()?;
    // A /31 holds two addresses and a /32 one, so stepping past the network
    // address would leave the block the caller allow-listed.
    if prefix >= 31 {
        return Some(network.to_string());
    }
    let first = u32::from(network).checked_add(1)?;
    Some(Ipv4Addr::from(first).to_string())
}

/// `config` with the values the service fills in for a member the caller left
/// out, so what the store holds is what the service would report.
///
/// A `HealthCheckConfig` member the service decides the behaviour of is
/// MATERIALISED here, with the value that behaviour amounts to, and every member
/// a check's `Type` has no behaviour for is left absent:
///
/// * `RequestInterval` and `FailureThreshold` carry the intervals their own
///   documentation names ("If you don't specify a value for RequestInterval, the
///   default value is 30 seconds", "if you don't specify a value for
///   FailureThreshold, the default value is three health checks"), and both are
///   "not supported when you specify a value for Type of RECOVERY_CONTROL" —
///   so they belong to the types that probe an endpoint
///   ([`ENDPOINT_HEALTH_CHECK_TYPES`]).
/// * `MeasureLatency` ("whether you want Amazon Route 53 to measure the latency
///   between health checkers ... and your endpoint") describes a probe of an
///   endpoint, is likewise "not supported ... for Type of RECOVERY_CONTROL", and
///   a check that measures nothing by itself is one that does not measure
///   latency.
/// * `EnableSNI` ("whether you want Amazon Route 53 to send the value of
///   FullyQualifiedDomainName to the endpoint in the client_hello message during
///   TLS negotiation") belongs to the same probing types, and the behaviour it
///   describes is what a probe that negotiates TLS does unless it is turned off
///   ([`TLS_HEALTH_CHECK_TYPES`]); a probe that negotiates none sends no
///   `client_hello` at all.
/// * `Inverted` ("whether you want Amazon Route 53 to invert the status of a
///   health check") and `Disabled` ("stops Route 53 from performing health
///   checks") are about the check's own status, which every type has, and a
///   check neither inverted nor stopped is one whose status is reported as
///   assessed.
/// * `ChildHealthChecks` is "(CALCULATED Health Checks Only) ... one
///   ChildHealthCheck element for each health check that you want to associate
///   with a CALCULATED health check", so the check whose health is a function of
///   that list carries the list — empty when it names none, which is a different
///   answer from a type that has no child list at all.
pub fn health_check_config_with_defaults(config: &HealthCheckConfig) -> HealthCheckConfig {
    let mut filled = config.clone();
    let kind = filled.r#type.clone();
    if ENDPOINT_HEALTH_CHECK_TYPES.contains(&kind.as_str()) {
        filled.request_interval = Some(filled.request_interval.unwrap_or(DEFAULT_REQUEST_INTERVAL));
        filled.failure_threshold =
            Some(filled.failure_threshold.unwrap_or(DEFAULT_FAILURE_THRESHOLD));
        filled.measure_latency = Some(filled.measure_latency.unwrap_or(DEFAULT_MEASURE_LATENCY));
        filled.enable_sni = Some(
            filled
                .enable_sni
                .unwrap_or_else(|| TLS_HEALTH_CHECK_TYPES.contains(&kind.as_str())),
        );
    }
    filled.inverted = Some(filled.inverted.unwrap_or(DEFAULT_INVERTED));
    filled.disabled = Some(filled.disabled.unwrap_or(DEFAULT_DISABLED));
    if kind == HEALTH_CHECK_TYPE_CALCULATED && filled.child_health_checks.is_none() {
        filled.child_health_checks = Some(Vec::new());
    }
    filled
}

/// Whether two `HealthCheckConfig`s describe the SAME health check, member by member.
///
/// `CreateHealthCheck` recognises a REPEATED request by its `CallerReference` plus "the same
/// settings as a previous request", and tells it from one that reuses the reference with
/// "one or more values that differ", so the two configurations have to be compared as
/// wholes. Written out member by member rather than derived, because the modelled shapes
/// carry only the traits the generator renders onto them: a member the model adds is a
/// member this comparison has to be taught, and the compiler says so.
pub fn health_check_config_eq(left: &HealthCheckConfig, right: &HealthCheckConfig) -> bool {
    left.ip_address == right.ip_address
        && left.port == right.port
        && left.r#type == right.r#type
        && left.resource_path == right.resource_path
        && left.fully_qualified_domain_name == right.fully_qualified_domain_name
        && left.search_string == right.search_string
        && left.request_interval == right.request_interval
        && left.failure_threshold == right.failure_threshold
        && left.measure_latency == right.measure_latency
        && left.inverted == right.inverted
        && left.disabled == right.disabled
        && left.health_threshold == right.health_threshold
        && left.child_health_checks == right.child_health_checks
        && left.enable_sni == right.enable_sni
        && left.regions == right.regions
        && alarm_identifier_eq(left.alarm_identifier.as_ref(), right.alarm_identifier.as_ref())
        && left.insufficient_data_health_status == right.insufficient_data_health_status
        && left.routing_control_arn == right.routing_control_arn
        && left.endpoint_type == right.endpoint_type
        && left.health_check_source_id == right.health_check_source_id
}

/// Whether two configurations name the same CloudWatch alarm, which is the one structured
/// member of a `HealthCheckConfig`.
fn alarm_identifier_eq(left: Option<&AlarmIdentifier>, right: Option<&AlarmIdentifier>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => left.region == right.region && left.name == right.name,
        _ => false,
    }
}

/// Whether a string member of a `HealthCheckConfig` carries a value at all.
///
/// Every one of those members is modelled with a minimum length of 0, so an
/// empty (or whitespace-only) value reaches a handler; it names no endpoint, no
/// path and no string to search for, so it counts as absent wherever a rule asks
/// whether the member was given. The ONE predicate every health-check rule asks
/// that question through, so the create that persists a configuration and the
/// update that changes one cannot disagree about what "given" means.
pub fn health_check_member_given(member: Option<&str>) -> bool {
    member.map(str::trim).is_some_and(|value| !value.is_empty())
}

/// The sentence a configuration carrying a port its `Type` takes no port for is
/// refused with (`InvalidInput`, HTTP 400), for the health-check type `kind`.
///
/// "Don't specify a value for Port when you specify a value for Type of
/// CLOUDWATCH_METRIC or CALCULATED" (`HealthCheckConfig$Port`): neither type
/// checks an endpoint, so there is no port to check one on. The ONE variable part
/// is the type's own prose name ([`health_check_type_prose`]), which is how Route 53
/// names the kind of check a refusal is about.
fn port_not_taken_message(kind: &str) -> String {
    format!(
        "Invalid parameter : {} health checks must not have a port specified.",
        health_check_type_prose(kind)
    )
}

/// The prose name Route 53 states a health-check TYPE by in a sentence about it,
/// or the modelled value itself for a type it states no prose name for.
///
/// The two types that check no endpoint are the ones such a sentence is about, and
/// the prose for the calculated one is the name this service's own refusal of a
/// repeated child health check already states it by
/// ([`DUPLICATE_CHILD_HEALTH_CHECKS_MESSAGE`]).
fn health_check_type_prose(kind: &str) -> &str {
    match kind {
        HEALTH_CHECK_TYPE_CALCULATED => "Calculated",
        HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC => "CloudWatch metric",
        other => other,
    }
}

/// The sentence a configuration whose `Type` searches a response body, yet names
/// no string to search for, is refused with (`InvalidInput`, HTTP 400).
///
/// A CONSTANT: the sentence is about the CLASS of check rather than about one of
/// the two string-match types, so it carries no value from the request — neither
/// the type nor the member that would have named the string.
pub const MISSING_SEARCH_STRING_MESSAGE: &str =
    "String match health checks must have a search string specified.";

/// The sentence a configuration whose `Type` reads a CloudWatch alarm, yet names
/// no alarm at all, is refused with (`InvalidInput`, HTTP 400).
///
/// A CONSTANT: Route 53 states the missing alarm as a sentence of its own,
/// carrying no value from the request — neither the type that needs the alarm nor
/// the member that would have named it — and it words the refusal for every
/// operation that persists a configuration.
pub const MISSING_ALARM_IDENTIFIER_MESSAGE: &str = "Alarm identifier must not be null.";

/// The MESSAGE a configuration that does not hold together is refused with, or
/// `None` when it holds together.
///
/// `HealthCheckConfig`'s members are conditional on its `Type`: the model
/// constrains each member on its own, so the rules that relate them — an
/// endpoint type needs an endpoint to check, a string-match type needs the
/// string to search for, an alarm-backed type needs the alarm, a
/// routing-control type needs the routing control, and the two types that check
/// no endpoint take no port — are the service's to enforce, under the
/// `InvalidInput` its model declares.
///
/// The WHOLE sentence, rather than a clause a caller prefixes: Route 53 states
/// the missing alarm as its own sentence ([`MISSING_ALARM_IDENTIFIER_MESSAGE`]),
/// so the sentence a refusal carries is settled here rather than at each of the
/// two call sites.
///
/// Shared by every operation that persists a configuration, so a configuration
/// an update leaves behind holds together exactly as one a create persisted
/// does.
pub fn health_check_config_problem(config: &HealthCheckConfig) -> Option<String> {
    let given = |member: &Option<String>| health_check_member_given(member.as_deref());
    let kind = config.r#type.as_str();
    // The children a CALCULATED check adds up are read on every assessment of it,
    // so the list's published maximum is held to here, whatever a request sends.
    let children = config.child_health_checks.as_deref().unwrap_or_default().len();
    if children > MAX_CHILD_HEALTH_CHECKS {
        return Some(format!(
            "Invalid request: HealthCheckConfig.ChildHealthChecks can name at most \
             {MAX_CHILD_HEALTH_CHECKS} child health checks; got {children}"
        ));
    }
    if ENDPOINT_HEALTH_CHECK_TYPES.contains(&kind) {
        // `IPAddress`: "If you don't specify a value for IPAddress, Route 53
        // sends a DNS request to resolve the domain name that you specify in
        // FullyQualifiedDomainName" — so one of the two has to be there for
        // there to be an endpoint at all.
        if !given(&config.ip_address) && !given(&config.fully_qualified_domain_name) {
            return Some(format!(
                "Invalid request: a {kind} health check must specify \
                 HealthCheckConfig.IPAddress or HealthCheckConfig.FullyQualifiedDomainName"
            ));
        }
        // `SearchString`: "If the value of Type is HTTP_STR_MATCH or
        // HTTPS_STR_MATCH, the string that you want Amazon Route 53 to search
        // for in the response body".
        if STRING_MATCH_HEALTH_CHECK_TYPES.contains(&kind) && !given(&config.search_string) {
            return Some(MISSING_SEARCH_STRING_MESSAGE.to_string());
        }
        return None;
    }
    // "Don't specify a value for Port when you specify a value for Type of
    // CLOUDWATCH_METRIC or CALCULATED."
    if matches!(
        kind,
        HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC | HEALTH_CHECK_TYPE_CALCULATED
    ) && config.port.is_some()
    {
        return Some(port_not_taken_message(kind));
    }
    match kind {
        // `AlarmIdentifier` "identifies the CloudWatch alarm that you want
        // Amazon Route 53 health checkers to use to determine whether the
        // specified health check is healthy", which is the whole of a
        // CLOUDWATCH_METRIC check's input — so a configuration of that type
        // carrying no alarm at all is refused with the sentence Route 53 states
        // a missing alarm identifier as.
        HEALTH_CHECK_TYPE_CLOUDWATCH_METRIC if config.alarm_identifier.is_none() => {
            Some(MISSING_ALARM_IDENTIFIER_MESSAGE.to_string())
        }
        // "The Amazon Resource Name (ARN) for the Route 53 Application Recovery
        // Controller routing control", which is what a RECOVERY_CONTROL check
        // follows.
        HEALTH_CHECK_TYPE_RECOVERY_CONTROL if !given(&config.routing_control_arn) => {
            Some(format!(
                "Invalid request: a {kind} health check must specify \
                 HealthCheckConfig.RoutingControlArn"
            ))
        }
        _ => None,
    }
}

/// The refusal text a CALCULATED configuration that names one child health check
/// more than once is answered with (`InvalidInput`, HTTP 400).
///
/// A CONSTANT: the sentence carries no request or state value at all — it names
/// neither the repeated id nor how often it was repeated — and it words the
/// refusal for every operation that persists a configuration, so the create that
/// stores a child list and the update that replaces one cannot word it
/// differently.
pub const DUPLICATE_CHILD_HEALTH_CHECKS_MESSAGE: &str =
    "Calculated health checks must not have duplicate child health check IDs.";

/// Whether `config` names one child health check more than once.
///
/// `ChildHealthChecks` is the set of health checks a CALCULATED check adds up:
/// "Route 53 adds up the number of health checks that Route 53 health checkers
/// consider to be healthy and compares that number with the value of
/// HealthThreshold" (`HealthCheckConfig$Type`), so an id named twice would be
/// counted twice and one endpoint's health would carry a threshold meant for
/// several. The ONE predicate every operation that persists a configuration asks,
/// beside [`crate::state::Route53State::missing_child_health_check`], so a list
/// the create refuses is not one an update can leave behind. A configuration of
/// any other type names no children, so there is nothing to compare.
pub fn repeats_a_child_health_check(config: &HealthCheckConfig) -> bool {
    if config.r#type != HEALTH_CHECK_TYPE_CALCULATED {
        return false;
    }
    let children = config.child_health_checks.as_deref().unwrap_or_default();
    let distinct: BTreeSet<&str> = children.iter().map(String::as_str).collect();
    distinct.len() != children.len()
}

/// The refusal text a read of a CALCULATED health check's checker observations
/// is answered with (`InvalidInput`, HTTP 400).
///
/// A CALCULATED health check has no endpoint and no checkers: "for health checks
/// that monitor the status of other health checks, Route 53 adds up the number
/// of health checks that Route 53 health checkers consider to be healthy and
/// compares that number with the value of HealthThreshold"
/// (`HealthCheckConfig$Type`). Its health is therefore a function of its
/// children, published as a CloudWatch metric, and not an observation any
/// checker made — so the operations that report per-checker observations refuse
/// it rather than answering with a list.
///
/// A CONSTANT: the sentence carries no request or state value at all, and it
/// names the status reader on BOTH of those paths — one refusal, one wording,
/// whichever of the two readers was called.
pub const CALCULATED_HEALTH_CHECK_OBSERVATIONS_MESSAGE: &str =
    "Invalid parameter : To get the status of a calculated health check, use either the Route 53 \
     console or the CloudWatch console. The GetHealthCheckStatus action can't return the health \
     of calculated health checks.";

/// Whether `config` is a health check whose health is computed from other health
/// checks rather than observed by Route 53's checkers.
///
/// The ONE predicate the two observation readers gate on, so they cannot
/// disagree about which health checks have checker observations to report.
pub fn health_check_is_calculated(config: &HealthCheckConfig) -> bool {
    config.r#type == HEALTH_CHECK_TYPE_CALCULATED
}
