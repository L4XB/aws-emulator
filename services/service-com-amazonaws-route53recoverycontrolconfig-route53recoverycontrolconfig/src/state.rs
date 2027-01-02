// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig service.
//!
//! Holds the cluster -> control panel -> routing control hierarchy, and the safety rules
//! a control panel scopes: every resource a
//! create call minted, keyed by the ARN that call handed the client. A handler reaches
//! it through [`service_state`] and answers from what is stored here — a describe or a
//! list never recomputes a body from its own request.
//!
//! Three values are DERIVED rather than stored, so no read can see them stale:
//!
//! * `Status` — computed from the instant the create call made the deployment due
//!   ([`deploy_due`]), so a resource reports `PENDING` until then and `DEPLOYED`
//!   afterwards without any operation writing it.
//! * `ControlPanel$RoutingControlCount` — counted from [`routing_controls`] on every
//!   projection ([`Store::routing_control_count`]).
//! * `Cluster$ClusterEndpoints` — the data-plane addresses a client DIALS to get or set a
//!   routing control state, so they are computed from the base URL this emulator is
//!   reachable at, as the asking request's own context reports it, with the cluster's own
//!   identity in their path ([`cluster_endpoints`]). Stored once at create time they would
//!   name wherever the emulator was reachable then, which is not where a later caller has
//!   to send its request. Their ORDER is the cluster's own —
//!   [`ClusterRecord::home_region`] leads, see [`cluster_endpoint_regions`] — so every read
//!   publishes the same order.
//!
//! The refusals every handler shares are worded here as well, so two operations cannot
//! say the same thing differently: the sentences a lookup, a reference and a dependent
//! refusal state, and [`read_resource_arn`], the gate every caller-supplied ARN passes
//! before it is resolved — its FORM ([`read_arn_format`]), then whether the caller may act
//! on the resource it names ([`authorize_resource_arn`]), both decided from the request
//! alone.
//!
//! The two rules the stored kinds share are stated once each, over a trait the kinds
//! implement rather than per kind: a resource's name identifies it within its parent
//! ([`holds_name_in_parent`] over [`NamedInParent`]), and the records a parent scopes are
//! listed in creation order ([`in_creation_order`] over [`CreatedInScope`]) — the one
//! projection every list operation of this service pages through.
//!
//! [`routing_controls`]: Store::routing_controls

/// The Amazon Route 53 health checks that FOLLOW a routing control stored here. They are
/// resources of Route 53, so they are read from that service's own store rather than held
/// beside the records above.
pub mod associated_health_checks;

/// How a create request's parameters become the string its `ClientToken` stands for: one
/// encoding no caller-supplied value can be read across, so two requests fingerprint alike
/// only when they ask for the same thing.
pub mod request_fingerprint;

pub use request_fingerprint::RequestFingerprint;

/// How a page of a list operation carries its position from one call to the next: the
/// opaque, authenticated `NextToken` every list operation of this service mints and
/// resolves, and the cut of one page out of an ordered projection.
pub mod page_cursor;

pub use page_cursor::{
    creation_position, page_scope, page_token, paginate, paginate_records, Page,
};

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ops::types::{
    AccessDeniedException, AssertionRule, Cluster, ClusterEndpoint, ControlPanel, GatingRule,
    RoutingControl, Rule, RuleConfig, ValidationException, NETWORK_TYPE_VALUES, RULE_TYPE_VALUES,
};

/// The ARN service segment Route 53 Application Recovery Controller's recovery-control
/// resources carry: AWS documents them as
/// `arn:aws:route53-recovery-control::<account>:cluster/<id>` (the model's
/// `arnNamespace`/`endpointPrefix`, `route53-recovery-control-config`, names the API
/// endpoint, not the resource namespace).
pub const ARN_SERVICE: &str = "route53-recovery-control";

/// Resource ARNs in this service are account-wide, not Regional — AWS writes them with
/// an empty Region segment (`arn:aws:route53-recovery-control::<account>:...`).
pub const ARN_REGION: &str = "";

/// The `Status` value a resource reports before its deployment is due.
pub const STATUS_PENDING: &str = "PENDING";

/// The `Status` value a resource reports once its deployment is due.
pub const STATUS_DEPLOYED: &str = "DEPLOYED";

/// The name AWS gives the control panel it creates together with a cluster.
pub const DEFAULT_CONTROL_PANEL_NAME: &str = "DefaultControlPanel";

/// How long after the create call a resource's `PENDING` -> `DEPLOYED` transition
/// becomes due.
///
/// AWS returns these resources `PENDING` and deploys them asynchronously, so the span
/// is this emulator's own choice; it is deliberately non-zero so a caller that reads
/// straight back still observes the transient status.
const DEPLOY_DELAY: Duration = Duration::from_millis(500);

/// The page size a list operation serves when the request names no `MaxResults`.
///
/// `ListRoutingControls$MaxResults` is modelled `range 1..1000`, so "unspecified" is
/// served as the whole modelled maximum.
pub const DEFAULT_PAGE_SIZE: usize = 1000;

/// The most clusters this store holds at once.
///
/// The model declares `ServiceQuotaExceededException` ("You attempted to create more
/// resources than the service allows based on service quotas") but states no number, so
/// the figure is CHOSEN: it exists to bound caller-driven growth of the store, not to
/// reproduce an AWS quota.
pub const MAX_CLUSTERS: usize = 100;

/// The most control panels this store holds at once — CHOSEN, for the same reason as
/// [`MAX_CLUSTERS`]. One of every cluster's panels is the default panel it was created
/// with, so this bounds the caller-created ones too.
pub const MAX_CONTROL_PANELS: usize = 1_000;

/// The most routing controls this store holds at once — CHOSEN, for the same reason as
/// [`MAX_CLUSTERS`].
pub const MAX_ROUTING_CONTROLS: usize = 10_000;

/// The most safety rules this store holds at once — CHOSEN, for the same reason as
/// [`MAX_CLUSTERS`].
pub const MAX_SAFETY_RULES: usize = 10_000;

/// The most `ClientToken` records the idempotency ledger remembers at once — CHOSEN,
/// for the same reason: a caller must not be able to grow the ledger without limit.
///
/// A forgotten token simply has no memory left: a replayed create then performs the
/// create again instead of returning the first resource.
pub const MAX_IDEMPOTENCY_TOKENS: usize = 10_000;

/// The Regions Route 53 ARC publishes a cluster data-plane endpoint in — "an array of
/// the five cluster endpoints (one for each supported Amazon Web Services Region)"
/// (`CreateCluster`'s documentation, via
/// `smithy_query(query="doc",shape="CreateCluster")`).
pub const CLUSTER_ENDPOINT_REGIONS: &[&str] = &[
    "ap-northeast-1",
    "ap-southeast-2",
    "eu-west-1",
    "us-east-1",
    "us-west-2",
];

/// The Region a request carrying no SigV4 credential scope is attributed to: the one
/// Region AWS serves this control plane from, so a cluster created by an unsigned request
/// is the cluster an AWS client creates when it names no Region of its own.
const DEFAULT_REGION: &str = "us-west-2";

/// The Region this request was addressed to, read off its SigV4 credential scope;
/// [`DEFAULT_REGION`] for a request that carries no scope.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The Region labels a cluster whose own Region is `home_region` publishes its endpoints
/// under, in the order it publishes them: the cluster's OWN Region first, then the
/// remaining supported Regions in [`CLUSTER_ENDPOINT_REGIONS`] order.
///
/// The published SET is the supported Regions, one endpoint each; the ORDER is the
/// cluster's. A cluster leads with the entry for the Region it itself lives in and is
/// addressed on, so a client that dials the first published entry — the common shortcut,
/// since this data plane has no generic Regional endpoint to fall back on — reaches the
/// endpoint of its own Region rather than one picked independently of the cluster.
///
/// A `home_region` the supported set does not name publishes no endpoint of its own, so
/// there is nothing for it to lead with and the supported Regions keep their own order.
/// Matching is case-insensitive, as a Region label read off a credential scope is.
pub fn cluster_endpoint_regions(home_region: &str) -> Vec<&'static str> {
    let mut regions: Vec<&'static str> = CLUSTER_ENDPOINT_REGIONS.to_vec();
    if let Some(at) = regions
        .iter()
        .position(|region| region.eq_ignore_ascii_case(home_region))
    {
        let own = regions.remove(at);
        regions.insert(0, own);
    }
    regions
}

/// The instant a create call performed now makes the resource's deployment due.
pub fn deploy_due() -> Instant {
    Instant::now() + DEPLOY_DELAY
}

/// The `Status` a resource whose deployment is due at `due` reports right now.
///
/// Purely a function of the clock, so reporting it writes nothing.
pub fn status_at(due: Instant) -> &'static str {
    if Instant::now() >= due {
        STATUS_DEPLOYED
    } else {
        STATUS_PENDING
    }
}

/// The Regional data-plane endpoints a cluster publishes, one per label in
/// [`CLUSTER_ENDPOINT_REGIONS`], for an emulator reachable at `endpoint_base`, in the
/// order a cluster whose own Region is `home_region` publishes them
/// ([`cluster_endpoint_regions`]).
///
/// `ClusterEndpoint$Endpoint` is not a label a client reads: it is the address the client
/// then SENDS its `GetRoutingControlState` / `UpdateRoutingControlState(s)` /
/// `ListRoutingControls` call to ("Specify an endpoint and Amazon Web Services Region when
/// you want to set or retrieve a routing control state in the cluster"), and the cluster
/// API has no generic regional endpoint to fall back on. So what is published is the one
/// address this emulator answers on — `endpoint_base`, the base URL
/// [`::smithy_server_runtime::OperationContext::endpoint`] reports ("the base URL a later
/// request addresses… Callers send normally signed requests to it") — and never a host
/// beneath AWS's own domain, which nothing here serves and which would send the call to
/// the real service.
///
/// An endpoint of a cluster belongs to THAT cluster: a client dials it to read and toggle
/// the routing controls the cluster hosts, and the cluster API serves no other cluster
/// there. On AWS the cluster's own identity is the first label of the host; here it is the
/// PATH of the published address ([`cluster_endpoint_path`]), because every address this
/// emulator can be dialled at is the one host it answers on — so what a client cannot
/// carry in the host it carries in the path, and the data plane reads back out of it which
/// cluster the request was addressed to
/// ([`cluster_addressed_by_path`]).
///
/// The model names no hostname of its own, and the cluster data plane this emulator serves
/// is served at that one base for every Region label, so the five entries differ in
/// `Region` alone: AWS documents a cluster as "a set of five redundant Regional endpoints"
/// against which the same routing controls are read and written, and here the one endpoint
/// is redundantly reachable under each label.
///
/// `NetworkType` takes no part in it either. It says which IP families the published
/// endpoints answer on (`IPV4` / `DUALSTACK`), which on AWS is a difference of hostname;
/// this emulator answers on exactly the address it is reachable at, whatever family that
/// address belongs to, so there is no second host to name.
///
/// The member's `@pattern ^[A-Za-z0-9:.\/_-]*$` describes the DNS names AWS itself vends
/// and admits no brackets, so an emulator bound to an IPv6 address cannot be named inside
/// it: RFC 3986 requires the brackets in an authority, and an address a client has to DIAL
/// is published as the client must dial it rather than trimmed into the pattern and left
/// unreachable. Every other base — a name, an IPv4 address, with or without a port — is
/// inside both the pattern and the `@length 1..128`.
pub fn cluster_endpoints(
    endpoint_base: &str,
    home_region: &str,
    cluster_arn: &str,
) -> Vec<(String, String)> {
    let endpoint = format!(
        "{}{}",
        endpoint_base.trim_end_matches('/'),
        cluster_endpoint_path(cluster_arn)
    );
    cluster_endpoint_regions(home_region)
        .into_iter()
        .map(|region| (region.to_string(), endpoint.clone()))
        .collect()
}

/// The path segment that names the cluster (data) plane on the one endpoint this emulator
/// serves its whole surface at, behind the reserved namespace segment
/// ([`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`]): the SigV4 signing
/// name of the cluster API, which is the plane a client reaches by dialling a cluster
/// endpoint.
pub const CLUSTER_DATA_PLANE_SEGMENT: &str = "route53-recovery-cluster";

/// The path a cluster's published data-plane endpoint carries, which is what names the
/// cluster in it: `/_aws/route53-recovery-cluster/<cluster id>`.
///
/// The id is the cluster's own ([`resource_id`] of its ARN), so one address identifies one
/// cluster, and [`cluster_addressed_by_path`] reads it back. Every character of it is
/// inside `ClusterEndpoint$Endpoint`'s own `@pattern ^[A-Za-z0-9:.\/_-]*$`.
#[must_use]
pub fn cluster_endpoint_path(cluster_arn: &str) -> String {
    format!(
        "/{namespace}/{CLUSTER_DATA_PLANE_SEGMENT}/{id}",
        namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE,
        id = resource_id(cluster_arn),
    )
}

/// The id of the cluster whose endpoint a request addressed to `path` was sent to — the one
/// [`cluster_endpoint_path`] wrote into the published address — or `None` for a path that
/// names no cluster endpoint of this plane, which is every request addressed to this
/// emulator's own endpoint without naming one.
///
/// Read segment by segment, so a trailing slash or a path a client appended to the address
/// it was handed still names the same cluster.
#[must_use]
pub fn cluster_addressed_by_path(path: &str) -> Option<&str> {
    use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};

    let (namespace, under_namespace) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, under_plane) = first_segment(under_namespace)?;
    if plane != CLUSTER_DATA_PLANE_SEGMENT {
        return None;
    }
    let (cluster, _within_cluster) = first_segment(under_plane)?;
    (!cluster.is_empty()).then_some(cluster)
}

/// One stored cluster.
#[derive(Debug, Clone)]
pub struct ClusterRecord {
    /// Creation order, so `ListClusters`-style ordering is stable: the minted id is
    /// opaque and carries no order.
    pub seq: u64,
    pub arn: String,
    pub name: String,
    /// The account that owns the cluster — this emulator's account id.
    pub owner: String,
    pub network_type: String,
    /// The Region this cluster lives in: the one its create call was addressed to
    /// ([`request_region`]). The cluster publishes its own Region's data-plane endpoint
    /// first ([`cluster_endpoint_regions`]), and that order belongs to the cluster rather
    /// than to the read, so every later projection publishes the same one.
    pub home_region: String,
    pub tags: BTreeMap<String, String>,
    /// The control panel AWS creates together with the cluster, and the one
    /// `CreateRoutingControl` attaches to when the request names none.
    pub default_control_panel_arn: String,
    /// When this cluster's `PENDING` -> `DEPLOYED` transition became due.
    pub deploy_due: Instant,
}

impl ClusterRecord {
    /// Move the cluster onto `network_type`, making the deployment of its data-plane
    /// endpoints due again — so a caller cannot write one half of the transition without
    /// the other.
    ///
    /// A request naming the network the cluster is already on writes NOTHING: there is no
    /// deployment to redo. The endpoints themselves are not written either way: they are
    /// projected from the address this emulator is reachable at ([`cluster_endpoints`]),
    /// which the network type does not decide here.
    ///
    /// Answers whether the record changed, so a caller can tell a redeploy from a
    /// no-op.
    pub fn set_network_type(&mut self, network_type: String) -> bool {
        if self.network_type == network_type {
            return false;
        }
        self.network_type = network_type;
        self.deploy_due = deploy_due();
        true
    }

    /// This record as the modelled `Cluster` shape — the single projection create,
    /// describe, list and update all answer with.
    ///
    /// `endpoint_base` is the base URL this emulator is reachable at
    /// (`smithy_server_runtime::OperationContext::endpoint`), from which the cluster's
    /// published data-plane endpoints are derived ([`cluster_endpoints`]): the address a
    /// client has to send a routing-control state call to is where this emulator answers,
    /// not where it answered when the cluster was created.
    pub fn to_cluster(&self, endpoint_base: &str) -> Cluster {
        Cluster {
            cluster_arn: Some(self.arn.clone()),
            cluster_endpoints: Some(
                cluster_endpoints(endpoint_base, &self.home_region, &self.arn)
                    .into_iter()
                    .map(|(region, endpoint)| ClusterEndpoint {
                        endpoint: Some(endpoint),
                        region: Some(region),
                    })
                    .collect(),
            ),
            name: Some(self.name.clone()),
            status: Some(status_at(self.deploy_due).to_string()),
            owner: Some(self.owner.clone()),
            network_type: Some(self.network_type.clone()),
        }
    }
}

/// One stored control panel.
#[derive(Debug, Clone)]
pub struct ControlPanelRecord {
    /// Creation order within the service, for a stable list page order.
    pub seq: u64,
    pub arn: String,
    pub cluster_arn: String,
    pub name: String,
    pub owner: String,
    /// True for the panel created together with the cluster.
    pub default_control_panel: bool,
    pub tags: BTreeMap<String, String>,
    pub deploy_due: Instant,
}

impl ControlPanelRecord {
    /// Move the control panel onto `name` — the only thing an update changes — making the
    /// deployment of the renamed panel due again.
    ///
    /// A request naming the name the panel already carries writes NOTHING, so it does not
    /// restart a deployment either.
    pub fn set_name(&mut self, name: String) {
        if self.name == name {
            return;
        }
        self.name = name;
        self.deploy_due = deploy_due();
    }

    /// This record as the modelled `ControlPanel` shape.
    ///
    /// `routing_control_count` is passed in because it is counted from the routing
    /// controls stored under this panel, never kept on the record.
    pub fn to_control_panel(&self, routing_control_count: i32) -> ControlPanel {
        ControlPanel {
            cluster_arn: Some(self.cluster_arn.clone()),
            control_panel_arn: Some(self.arn.clone()),
            default_control_panel: Some(self.default_control_panel),
            name: Some(self.name.clone()),
            routing_control_count: Some(routing_control_count),
            status: Some(status_at(self.deploy_due).to_string()),
            owner: Some(self.owner.clone()),
            // The wire publishes a control panel's ARN under the generic member name as
            // well as the typed one, holding the same value — the one stored ARN fills
            // both, so the two can never disagree.
            arn: Some(self.arn.clone()),
        }
    }
}

/// One stored routing control.
#[derive(Debug, Clone)]
pub struct RoutingControlRecord {
    /// Creation order within the service, which is the order `ListRoutingControls`
    /// pages through.
    pub seq: u64,
    pub arn: String,
    pub control_panel_arn: String,
    pub cluster_arn: String,
    pub name: String,
    pub owner: String,
    /// The tags the tagging operations hold on this routing control. `CreateRoutingControl`
    /// models no `Tags` member, so a created one starts untagged.
    pub tags: BTreeMap<String, String>,
    pub deploy_due: Instant,
    /// The sequence number of the Route 53 health check state that backs this routing
    /// control, which the wire reports beside the control's modelled members.
    ///
    /// A control's own number, starting at [`FIRST_HEALTH_CHECK_SEQUENCE_NUMBER`] when it
    /// is created and advanced by [`Self::set_name`] whenever the control's configuration
    /// is deployed again — the only change a client of this API can make to it. The model
    /// declares no such member, so what a caller may rely on is that it is there, that it
    /// is a number, and that reading the control twice reports the same one; the span
    /// between two numbers is this emulator's own choice.
    pub health_check_sequence_number: i64,
}

/// The sequence number a routing control's backing health check starts at.
pub const FIRST_HEALTH_CHECK_SEQUENCE_NUMBER: i64 = 1;

impl RoutingControlRecord {
    /// Move the routing control onto `name` — the only thing an update changes — making
    /// the deployment of the changed configuration due again.
    ///
    /// A request naming the name the control already carries writes NOTHING, so it does
    /// not restart a deployment either.
    pub fn set_name(&mut self, name: String) {
        if self.name == name {
            return;
        }
        self.name = name;
        self.deploy_due = deploy_due();
        // Deploying the changed configuration advances the backing health check's
        // sequence number with it, so a client ordering health-check updates off that
        // number sees the new configuration as the later one.
        self.health_check_sequence_number = self.health_check_sequence_number.saturating_add(1);
    }

    /// This record as the `RoutingControl` shape the wire carries: the modelled members
    /// plus the health-check sequence number the endpoint reports beside them.
    pub fn to_routing_control(&self) -> RoutingControl {
        RoutingControl {
            control_panel_arn: Some(self.control_panel_arn.clone()),
            name: Some(self.name.clone()),
            routing_control_arn: Some(self.arn.clone()),
            status: Some(status_at(self.deploy_due).to_string()),
            owner: Some(self.owner.clone()),
            route53_health_check_sequence_number: Some(self.health_check_sequence_number),
        }
    }
}

/// The two kinds of safety rule, with the routing controls each kind evaluates.
///
/// A safety rule is one of them and never both: an assertion rule asserts its
/// `RuleConfig` over the controls a transaction changes, a gating rule evaluates its
/// `RuleConfig` over gating controls to decide whether its target controls may change at
/// all. Storing the controls inside the kind is what keeps a rule from holding the
/// members of the other kind.
#[derive(Debug, Clone)]
pub enum SafetyRuleControls {
    /// An assertion rule's `AssertedControls`.
    Assertion { asserted_controls: Vec<String> },
    /// A gating rule's `GatingControls` and the `TargetControls` they gate.
    Gating {
        gating_controls: Vec<String>,
        target_controls: Vec<String>,
    },
}

impl SafetyRuleControls {
    /// Every routing control the rule references, in the order its members declare them.
    pub fn referenced(&self) -> impl Iterator<Item = &str> {
        let (first, second) = match self {
            Self::Assertion { asserted_controls } => (asserted_controls, None),
            Self::Gating {
                gating_controls,
                target_controls,
            } => (gating_controls, Some(target_controls)),
        };
        first
            .iter()
            .chain(second.into_iter().flatten())
            .map(String::as_str)
    }

    /// Whether the rule references `routing_control_arn` — as a control it evaluates or as
    /// one it gates.
    pub fn references(&self, routing_control_arn: &str) -> bool {
        self.referenced()
            .any(|referenced| referenced == routing_control_arn)
    }

    /// This rule's kind and controls as fingerprinted parameters, for an idempotency
    /// fingerprint ([`RequestFingerprint`]).
    ///
    /// The kind leads and each control list is nested on its own, so two requests that
    /// differ only in how the same controls are split between a gating rule's two lists —
    /// or in which kind of rule holds them — fingerprint differently, whatever the control
    /// ARNs themselves carry.
    pub fn fingerprint(&self) -> RequestFingerprint {
        let fingerprint = RequestFingerprint::new().field(self.kind());
        match self {
            Self::Assertion { asserted_controls } => {
                fingerprint.list(asserted_controls.iter().map(String::as_str))
            }
            Self::Gating {
                gating_controls,
                target_controls,
            } => fingerprint
                .list(gating_controls.iter().map(String::as_str))
                .list(target_controls.iter().map(String::as_str)),
        }
    }

    /// The kind of rule this is, as the `Rule` projection and an update's refusal name
    /// it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Assertion { .. } => ASSERTION_RULE_KIND,
            Self::Gating { .. } => GATING_RULE_KIND,
        }
    }
}

/// The name the assertion kind of safety rule is known by, which is also the member
/// `Rule` reports one under (`smithy_query(query="shape",shape="Rule")`).
pub const ASSERTION_RULE_KIND: &str = "ASSERTION";

/// The name the gating kind of safety rule is known by, and the member `Rule` reports one
/// under.
pub const GATING_RULE_KIND: &str = "GATING";

/// One stored safety rule, of either kind.
#[derive(Debug, Clone)]
pub struct SafetyRuleRecord {
    /// Creation order within the service, which is the order `ListSafetyRules` pages
    /// through.
    pub seq: u64,
    pub arn: String,
    /// The control panel the rule is scoped to: a safety rule guards the routing controls
    /// of one panel.
    pub control_panel_arn: String,
    pub name: String,
    pub owner: String,
    /// The evaluation period, in milliseconds, the rule holds changes off for.
    pub wait_period_ms: i32,
    pub rule_config: RuleConfig,
    /// Which kind of rule this is, and the controls that kind evaluates.
    pub controls: SafetyRuleControls,
    pub tags: BTreeMap<String, String>,
    pub deploy_due: Instant,
}

impl SafetyRuleRecord {
    /// Move the rule onto `name` and `wait_period_ms` — the only two things an update
    /// changes — making the deployment of the changed configuration due again.
    ///
    /// A request naming the name and wait period the rule already carries writes NOTHING,
    /// so it does not restart a deployment either.
    pub fn set_name_and_wait_period(&mut self, name: String, wait_period_ms: i32) {
        if self.name == name && self.wait_period_ms == wait_period_ms {
            return;
        }
        self.name = name;
        self.wait_period_ms = wait_period_ms;
        self.deploy_due = deploy_due();
    }

    /// This record as the modelled `AssertionRule` shape, or `None` when it is a gating
    /// rule.
    pub fn to_assertion_rule(&self) -> Option<AssertionRule> {
        let SafetyRuleControls::Assertion { asserted_controls } = &self.controls else {
            return None;
        };
        Some(AssertionRule {
            asserted_controls: asserted_controls.clone(),
            control_panel_arn: self.control_panel_arn.clone(),
            name: self.name.clone(),
            rule_config: self.rule_config.clone(),
            safety_rule_arn: self.arn.clone(),
            status: status_at(self.deploy_due).to_string(),
            wait_period_ms: self.wait_period_ms,
            owner: Some(self.owner.clone()),
            // The wire publishes a safety rule's ARN under the generic member name as
            // well as the typed one, holding the same value — the one stored ARN fills
            // both, so the two can never disagree.
            arn: Some(self.arn.clone()),
        })
    }

    /// This record as the modelled `GatingRule` shape, or `None` when it is an assertion
    /// rule.
    pub fn to_gating_rule(&self) -> Option<GatingRule> {
        let SafetyRuleControls::Gating {
            gating_controls,
            target_controls,
        } = &self.controls
        else {
            return None;
        };
        Some(GatingRule {
            control_panel_arn: self.control_panel_arn.clone(),
            gating_controls: gating_controls.clone(),
            name: self.name.clone(),
            rule_config: self.rule_config.clone(),
            safety_rule_arn: self.arn.clone(),
            status: status_at(self.deploy_due).to_string(),
            target_controls: target_controls.clone(),
            wait_period_ms: self.wait_period_ms,
            owner: Some(self.owner.clone()),
            // The generic ARN member, as on an assertion rule above.
            arn: Some(self.arn.clone()),
        })
    }

    /// This record as the modelled `Rule` shape a list page carries: the one member its
    /// kind fills, and nothing under the other.
    pub fn to_rule(&self) -> Rule {
        Rule {
            assertion: self.to_assertion_rule(),
            gating: self.to_gating_rule(),
        }
    }
}

/// A stored record whose NAME identifies it within the parent that scopes it: a control
/// panel within its cluster, a routing control within its control panel, a safety rule
/// within its control panel.
///
/// The three kinds state ONE rule about their names, so they answer it through the one
/// predicate [`holds_name_in_parent`] rather than each carrying a copy of it; this trait is
/// what lets that predicate read the three members the rule is about off any of them.
pub trait NamedInParent {
    /// This record's own ARN — the identity a rename excludes itself by.
    fn record_arn(&self) -> &str;

    /// The name this record holds inside its parent.
    fn record_name(&self) -> &str;

    /// The ARN of the parent the record's name is unique within.
    fn parent_arn(&self) -> &str;
}

impl NamedInParent for ControlPanelRecord {
    fn record_arn(&self) -> &str {
        &self.arn
    }

    fn record_name(&self) -> &str {
        &self.name
    }

    /// A control panel is scoped by its cluster.
    fn parent_arn(&self) -> &str {
        &self.cluster_arn
    }
}

impl NamedInParent for RoutingControlRecord {
    fn record_arn(&self) -> &str {
        &self.arn
    }

    fn record_name(&self) -> &str {
        &self.name
    }

    /// A routing control is scoped by its control panel, not by the cluster above it.
    fn parent_arn(&self) -> &str {
        &self.control_panel_arn
    }
}

impl NamedInParent for SafetyRuleRecord {
    fn record_arn(&self) -> &str {
        &self.arn
    }

    fn record_name(&self) -> &str {
        &self.name
    }

    /// A safety rule is scoped by the control panel whose routing controls it guards.
    fn parent_arn(&self) -> &str {
        &self.control_panel_arn
    }
}

/// Whether `record` is the resource holding `name` inside the parent `parent_arn` names,
/// other than the resource `except_arn` names.
///
/// The ONE reading of "a resource's name identifies it within its parent, excluding the
/// resource being renamed" this service has: the create of each kind asks it with
/// `except_arn` `None`, the rename with the ARN of the resource it is renaming, so a
/// rename onto the name that resource already carries is never refused as taken. Written
/// against [`NamedInParent`] as a trait OBJECT, so the kinds share one compiled predicate
/// and cannot drift apart on how a name is compared or how the renamed resource is
/// excluded.
pub fn holds_name_in_parent(
    record: &dyn NamedInParent,
    parent_arn: &str,
    name: &str,
    except_arn: Option<&str>,
) -> bool {
    record.parent_arn() == parent_arn
        && record.record_name() == name
        && except_arn.is_none_or(|arn| record.record_arn() != arn)
}

/// A stored record the store handed a CREATION-ORDER number, inside the scope that holds
/// it: a cluster in the account, a control panel in its cluster, a routing control in its
/// control panel, a safety rule in its control panel.
///
/// The four kinds state ONE rule about the order they are listed in, so they answer it
/// through the one projection [`in_creation_order`] rather than each carrying a copy of
/// it; this trait is what lets that projection read the two members the rule is about —
/// the creation-order number and the scope — off any of them.
pub trait CreatedInScope {
    /// The creation-order number [`Store::next_seq`] handed this record when it was
    /// stored.
    fn creation_seq(&self) -> u64;

    /// The ARN of the parent that scopes this record, or `None` for a record the account
    /// alone scopes.
    fn scope_arn(&self) -> Option<&str>;
}

impl CreatedInScope for ClusterRecord {
    fn creation_seq(&self) -> u64 {
        self.seq
    }

    /// A cluster has no parent resource: the account alone scopes it.
    fn scope_arn(&self) -> Option<&str> {
        None
    }
}

impl CreatedInScope for ControlPanelRecord {
    fn creation_seq(&self) -> u64 {
        self.seq
    }

    /// A control panel is scoped by its cluster.
    fn scope_arn(&self) -> Option<&str> {
        Some(&self.cluster_arn)
    }
}

impl CreatedInScope for RoutingControlRecord {
    fn creation_seq(&self) -> u64 {
        self.seq
    }

    /// A routing control is scoped by its control panel, not by the cluster above it.
    fn scope_arn(&self) -> Option<&str> {
        Some(&self.control_panel_arn)
    }
}

impl CreatedInScope for SafetyRuleRecord {
    fn creation_seq(&self) -> u64 {
        self.seq
    }

    /// A safety rule is scoped by the control panel whose routing controls it guards.
    fn scope_arn(&self) -> Option<&str> {
        Some(&self.control_panel_arn)
    }
}

/// Whether `record` belongs to the scope `scope_arn` names — every record when the scope
/// is `None`, which is how an account-wide read asks.
///
/// The ONE reading of "a record belongs to the parent that scopes it" this service has.
/// Written against [`CreatedInScope`] as a trait OBJECT, so the kinds share one compiled
/// predicate and cannot drift apart on how a record is matched against its parent.
pub fn belongs_to_scope(record: &dyn CreatedInScope, scope_arn: Option<&str>) -> bool {
    scope_arn.is_none_or(|arn| record.scope_arn() == Some(arn))
}

/// The records of `scope_arn` among `records`, in the order the store holds them — the
/// in-place scan a COUNT or an existence test asks, which orders nothing and allocates
/// nothing.
///
/// Membership is [`belongs_to_scope`], the same reading the ordered projection
/// ([`in_creation_order`]) walks, so a count can never disagree with the page it counts.
pub fn in_scope<'a, R: CreatedInScope + 'a>(
    records: impl Iterator<Item = &'a R>,
    scope_arn: Option<&'a str>,
) -> impl Iterator<Item = &'a R> {
    records.filter(move |record| belongs_to_scope(*record, scope_arn))
}

/// The records of `scope_arn` among `records`, in CREATION order — the one projection
/// every list operation of this service pages through ([`paginate`]).
///
/// Stated once for every kind of record here, so the kinds cannot drift apart on what a
/// list page holds or on the order it holds it in: the records that belong to the parent
/// ([`belongs_to_scope`]), ordered by the creation-order number the store handed each of
/// them ([`Store::next_seq`]). The key a record is keyed by in the store is an opaque
/// minted id and carries no order, so the ordering has to come from that number.
pub fn in_creation_order<'a, R: CreatedInScope + 'a>(
    records: impl Iterator<Item = &'a R>,
    scope_arn: Option<&str>,
) -> Vec<&'a R> {
    let mut found: Vec<&'a R> = records
        .filter(|record| belongs_to_scope(*record, scope_arn))
        .collect();
    found.sort_by_key(|record| record.creation_seq());
    found
}

/// The `ValidationException$Message` every create of this service refuses a `ClientToken`
/// already spent on ANOTHER request with.
///
/// The refusal is about the token rather than about any one member, so the sentence has no
/// variable part: nothing from the request or from the store is interpolated into it, and
/// the creates state it alike so the class cannot be worded two ways.
pub const CLIENT_TOKEN_ALREADY_USED_MESSAGE: &str =
    "The client token included in the request has already been used by another request";

/// What a `ClientToken` the store has already seen means for the call replaying it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenOutcome {
    /// The token is new: perform the create.
    Fresh,
    /// The token already created this resource with the same request: answer with it.
    Replay(String),
    /// The token already created a resource from a DIFFERENT request: refuse.
    Mismatch,
}

/// One `ClientToken` the store has honoured.
#[derive(Debug, Clone)]
struct IdempotencyRecord {
    /// The ARN the first call minted.
    arn: String,
    /// The request the first call carried, so a token replayed with different
    /// parameters is distinguishable from a true retry.
    fingerprint: String,
}

/// Per-service state for com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsRoute53recoverycontrolconfigRoute53recoverycontrolconfigState {
    /// Every created cluster, keyed by its ARN — the only identity a client holds.
    pub clusters: BTreeMap<String, ClusterRecord>,
    /// Every created control panel, keyed by its ARN.
    pub control_panels: BTreeMap<String, ControlPanelRecord>,
    /// Every created routing control, keyed by its ARN.
    pub routing_controls: BTreeMap<String, RoutingControlRecord>,
    /// Every created safety rule, of either kind, keyed by its ARN.
    pub safety_rules: BTreeMap<String, SafetyRuleRecord>,
    /// The resource policy attached to a cluster, keyed by that cluster's ARN — what
    /// `GetResourcePolicy` reports.
    ///
    /// A recovery-control resource policy is attached OUTSIDE this API (sharing a
    /// cluster with another account is what creates one), so no operation of this model
    /// writes this map: it is written through [`Store::attach_resource_policy`] and read
    /// through [`Store::resource_policy_of`], and a cluster nothing has attached a policy
    /// to simply holds no entry here.
    resource_policies: BTreeMap<String, String>,
    /// `"<Operation>#<ClientToken>"` -> the resource that token created. Held to
    /// [`MAX_IDEMPOTENCY_TOKENS`] by [`Self::remember_token`].
    idempotency: BTreeMap<String, IdempotencyRecord>,
    /// The order tokens entered `idempotency`, so the ledger can be held to
    /// [`MAX_IDEMPOTENCY_TOKENS`] by forgetting the oldest.
    idempotency_order: VecDeque<String>,
    /// Advanced once per minted id, so an id is never a function of the request.
    id_seed: u64,
    /// Advanced once per created resource, giving each record its creation order.
    seq_counter: u64,
    /// The secret this store's page tokens are authenticated under, drawn from the
    /// system's randomness when the store is created and never reported
    /// ([`page_cursor`]), so a continuation token names a position only in the store
    /// that issued it.
    page_token_key: ::service_common::page_tokens::PageTokenKey,
}

/// A convenient alias for this service's store, which the handlers name a lot.
pub type Store = ComAmazonawsRoute53recoverycontrolconfigRoute53recoverycontrolconfigState;

impl ComAmazonawsRoute53recoverycontrolconfigRoute53recoverycontrolconfigState {
    /// Mint a fresh id in the 8-4-4-4-12 hexadecimal form AWS gives these resources.
    ///
    /// Drawn from a counter the state advances (seeded from the clock on first use),
    /// never from the request, so creating the same resource twice yields two ids.
    pub fn mint_id(&mut self) -> String {
        let high = self.next_id_word();
        let low = splitmix64(high);
        let hex = format!("{high:016x}{low:016x}");
        format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    }

    /// Mint a fresh SAFETY-RULE id: sixteen lowercase hexadecimal characters.
    ///
    /// A safety rule's id is not written in the 8-4-4-4-12 form the other
    /// recovery-control resources carry — AWS lays a safety-rule ARN out as
    /// `…:controlpanel/<control panel id>/safetyrule/<sixteen hexadecimal characters>`,
    /// so the FORM a client reads off the ARN it is handed is minted to match. The value
    /// itself is drawn from the same counter as every other id and is never a function of
    /// the request.
    pub fn mint_safety_rule_id(&mut self) -> String {
        format!("{:016x}", self.next_id_word())
    }

    /// The next 64 bits of the id stream, advancing the state's own seed (seeded from the
    /// clock on first use) so no id is a function of the request.
    fn next_id_word(&mut self) -> u64 {
        if self.id_seed == 0 {
            self.id_seed = now_nanos();
        }
        self.id_seed = splitmix64(self.id_seed);
        self.id_seed
    }

    /// The next creation-order number.
    pub fn next_seq(&mut self) -> u64 {
        self.seq_counter = self.seq_counter.wrapping_add(1);
        self.seq_counter
    }

    /// Whether the store already holds [`MAX_CLUSTERS`] clusters, so another create
    /// must be refused rather than grow it.
    pub fn clusters_full(&self) -> bool {
        self.clusters.len() >= MAX_CLUSTERS
    }

    /// Whether the store already holds [`MAX_CONTROL_PANELS`] control panels.
    pub fn control_panels_full(&self) -> bool {
        self.control_panels.len() >= MAX_CONTROL_PANELS
    }

    /// Whether the store already holds [`MAX_ROUTING_CONTROLS`] routing controls.
    pub fn routing_controls_full(&self) -> bool {
        self.routing_controls.len() >= MAX_ROUTING_CONTROLS
    }

    /// Whether the store already holds [`MAX_SAFETY_RULES`] safety rules.
    pub fn safety_rules_full(&self) -> bool {
        self.safety_rules.len() >= MAX_SAFETY_RULES
    }

    /// How many safety rules are stored under `control_panel_arn`.
    ///
    /// Scanned in place ([`in_scope`]): a count needs no ordering.
    pub fn safety_rule_count(&self, control_panel_arn: &str) -> usize {
        in_scope(self.safety_rules.values(), Some(control_panel_arn)).count()
    }

    /// How many safety rules are stored under ANY control panel of the cluster
    /// `cluster_arn` names — the default panel the cluster is created with and removed
    /// with included.
    ///
    /// A safety rule is scoped to a control panel, which is scoped to a cluster, so these
    /// are the rules the cluster still owns through its panels: what the delete of a
    /// cluster asks before removing the cluster and the default panel with it, so no rule
    /// is left behind naming a control panel that is gone.
    pub fn safety_rules_under_cluster(&self, cluster_arn: &str) -> usize {
        self.safety_rules
            .values()
            .filter(|rule| {
                self.control_panels
                    .get(&rule.control_panel_arn)
                    .is_some_and(|panel| panel.cluster_arn == cluster_arn)
            })
            .count()
    }

    /// Whether any stored safety rule references `routing_control_arn` — as a control it
    /// evaluates or as one it gates.
    ///
    /// A routing control a rule names is a dependent of that rule, so this is what the
    /// delete of a routing control asks before removing it.
    pub fn safety_rules_reference(&self, routing_control_arn: &str) -> bool {
        self.safety_rules
            .values()
            .any(|rule| rule.controls.references(routing_control_arn))
    }

    /// The safety rule `control_panel_arn` already holds under `name`, other than the
    /// rule `except_arn` names, or `None` when that name is free there.
    ///
    /// A rule's name identifies it within its control panel, so this is what the create
    /// and the update both ask before taking a name; the record is answered rather than a
    /// yes/no because the refusal names the colliding rule's own id. Scanned in place: no
    /// ordering is needed to answer it. The predicate itself is [`holds_name_in_parent`],
    /// the one reading of the rule every kind here shares.
    pub fn safety_rule_named(
        &self,
        control_panel_arn: &str,
        name: &str,
        except_arn: Option<&str>,
    ) -> Option<&SafetyRuleRecord> {
        self.safety_rules
            .values()
            .find(|rule| holds_name_in_parent(*rule, control_panel_arn, name, except_arn))
    }

    /// The control panel `cluster_arn` already holds under `name`, other than the panel
    /// `except_arn` names, or `None` when that name is free there.
    ///
    /// A control panel's name identifies it within its cluster, so this is what the create
    /// and the rename both ask before taking a name; the record is answered rather than a
    /// yes/no because the refusal names the colliding panel's own id. Scanned in place: no
    /// ordering is needed to answer it. The predicate itself is [`holds_name_in_parent`].
    pub fn control_panel_named(
        &self,
        cluster_arn: &str,
        name: &str,
        except_arn: Option<&str>,
    ) -> Option<&ControlPanelRecord> {
        self.control_panels
            .values()
            .find(|panel| holds_name_in_parent(*panel, cluster_arn, name, except_arn))
    }

    /// `control_panel_arn`'s safety rules in creation order — the order a list page walks,
    /// with both kinds interleaved as they were created.
    ///
    /// The projection itself is [`in_creation_order`], the one reading of that order every
    /// kind of record here shares.
    pub fn ordered_safety_rules(&self, control_panel_arn: &str) -> Vec<&SafetyRuleRecord> {
        in_creation_order(self.safety_rules.values(), Some(control_panel_arn))
    }

    /// How many routing controls are stored under `control_panel_arn`.
    ///
    /// This is what `ControlPanel$RoutingControlCount` reports, so the count can never
    /// drift from the routing controls a list call returns. Scanned in place ([`in_scope`]):
    /// a count needs no ordering.
    pub fn routing_control_count(&self, control_panel_arn: &str) -> i32 {
        in_scope(self.routing_controls.values(), Some(control_panel_arn))
            .count()
            .try_into()
            .unwrap_or(i32::MAX)
    }

    /// The routing control `control_panel_arn` already holds under `name`, other than the
    /// control `except_arn` names, or `None` when that name is free there.
    ///
    /// A routing control's name identifies it within its control panel, so this is what
    /// the create and the update both ask before taking a name; the record is answered
    /// rather than a yes/no because the refusal names the colliding control's own id.
    /// Scanned in place: no ordering is needed to answer it. The predicate itself is
    /// [`holds_name_in_parent`].
    pub fn routing_control_named(
        &self,
        control_panel_arn: &str,
        name: &str,
        except_arn: Option<&str>,
    ) -> Option<&RoutingControlRecord> {
        self.routing_controls
            .values()
            .find(|rc| holds_name_in_parent(*rc, control_panel_arn, name, except_arn))
    }

    /// `control_panel_arn`'s routing controls in creation order ([`in_creation_order`]).
    pub fn ordered_routing_controls(&self, control_panel_arn: &str) -> Vec<&RoutingControlRecord> {
        in_creation_order(self.routing_controls.values(), Some(control_panel_arn))
    }

    /// Every stored cluster, in creation order — the order an account-wide list pages
    /// through ([`in_creation_order`], asked with no parent because the account alone
    /// scopes a cluster).
    pub fn ordered_clusters(&self) -> Vec<&ClusterRecord> {
        in_creation_order(self.clusters.values(), None)
    }

    /// The stored control panels in creation order: those of one cluster when
    /// `cluster_arn` names one, otherwise every panel in the account.
    ///
    /// `ListControlPanels` scopes its page with the optional filter; the operations that
    /// work on one cluster pass `Some(..)`. The projection is [`in_creation_order`], which
    /// reads an absent scope as the account-wide one.
    pub fn ordered_control_panels(&self, cluster_arn: Option<&str>) -> Vec<&ControlPanelRecord> {
        in_creation_order(self.control_panels.values(), cluster_arn)
    }

    /// The control panels stored under the cluster `cluster_arn` names, in the order the
    /// store holds them.
    ///
    /// The in-place scan ([`in_scope`]) for a caller that only has to COUNT or test the
    /// cluster's panels — the delete of a cluster, which refuses while the cluster still
    /// owns a panel the caller created — so it neither allocates nor orders a projection it
    /// would throw away. [`Self::ordered_control_panels`] is the same records in creation
    /// order, for a page that publishes them.
    pub fn control_panels_in_cluster<'a>(
        &'a self,
        cluster_arn: &'a str,
    ) -> impl Iterator<Item = &'a ControlPanelRecord> {
        in_scope(self.control_panels.values(), Some(cluster_arn))
    }

    /// What a create call carrying `token` for `operation` should do, given the request
    /// `fingerprint`.
    ///
    /// A request with no token is always [`TokenOutcome::Fresh`]: `@idempotencyToken`
    /// makes the member optional, and without one there is nothing to replay.
    ///
    /// Equal fingerprints are taken to be the SAME request, so the fingerprint a handler
    /// builds must stand for its request alone ([`RequestFingerprint`]).
    pub fn token_outcome(
        &self,
        operation: &str,
        token: Option<&str>,
        fingerprint: &str,
    ) -> TokenOutcome {
        let Some(token) = token else {
            return TokenOutcome::Fresh;
        };
        match self.idempotency.get(&token_key(operation, token)) {
            None => TokenOutcome::Fresh,
            Some(record) if record.fingerprint == fingerprint => {
                TokenOutcome::Replay(record.arn.clone())
            }
            Some(_) => TokenOutcome::Mismatch,
        }
    }

    /// Remember that `token` created `arn` from the request `fingerprint`, forgetting
    /// the oldest records once the ledger is at [`MAX_IDEMPOTENCY_TOKENS`].
    pub fn remember_token(
        &mut self,
        operation: &str,
        token: Option<&str>,
        fingerprint: &str,
        arn: &str,
    ) {
        let Some(token) = token else {
            return;
        };
        let key = token_key(operation, token);
        let record = IdempotencyRecord {
            arn: arn.to_string(),
            fingerprint: fingerprint.to_string(),
        };
        if self.idempotency.insert(key.clone(), record).is_none() {
            self.idempotency_order.push_back(key);
        }
        while self.idempotency_order.len() > MAX_IDEMPOTENCY_TOKENS {
            if let Some(oldest) = self.idempotency_order.pop_front() {
                self.idempotency.remove(&oldest);
            }
        }
    }

    /// Forget every token that created a resource whose ARN starts with `arn_prefix`.
    ///
    /// Called by the deletes, so a create/delete loop cannot grow the ledger and no
    /// token can report a resource that is gone as if it were still there. The prefix
    /// form is what releases a control panel's routing-control tokens with it: AWS
    /// nests a routing control's ARN inside its control panel's.
    pub fn forget_tokens_for(&mut self, arn_prefix: &str) {
        let ledger = &mut self.idempotency;
        let order = &mut self.idempotency_order;
        ledger.retain(|_, record| !record.arn.starts_with(arn_prefix));
        order.retain(|key| ledger.contains_key(key));
    }

    /// How many `ClientToken` records the ledger currently holds.
    pub fn idempotency_len(&self) -> usize {
        self.idempotency.len()
    }

    /// The secret this store's page tokens are authenticated under, for a list operation
    /// about to mint one or to read one back ([`page_cursor`]).
    ///
    /// Handed back as a COPY, so a read takes the key off the store and goes on to borrow
    /// the records it is about to report in the same call. The key itself is never
    /// reported: it leaves this store only as the authenticator over a cursor.
    pub fn page_token_key(&self) -> ::service_common::page_tokens::PageTokenKey {
        self.page_token_key
    }

    /// Whether this store holds a resource of ANY kind under `arn`.
    ///
    /// The one ARN -> record resolution across every kind is [`Self::tags_of`], which the
    /// tagging operations resolve their `ResourceArn` through; an operation that only
    /// needs to know whether the resource exists asks here rather than repeating that
    /// walk.
    pub fn holds_resource(&self, arn: &str) -> bool {
        self.tags_of(arn).is_some()
    }

    /// The resource policy attached to the cluster `arn` names, or `None` when that
    /// cluster holds none — and `None` for an ARN this store holds no cluster under, so no
    /// read can report a policy for a resource that is gone.
    ///
    /// `GetResourcePolicy` is documented as the policy "for a cluster", so only a cluster
    /// ARN can resolve to one.
    pub fn resource_policy_of(&self, arn: &str) -> Option<&str> {
        if !self.clusters.contains_key(arn) {
            return None;
        }
        self.resource_policies.get(arn).map(String::as_str)
    }

    /// Attach `policy` to the cluster `cluster_arn` names, replacing whatever it held,
    /// and answer whether that cluster exists — the write [`Self::resource_policy_of`]
    /// is the read of.
    ///
    /// NOT dead code and not reachable from any operation of this model: a recovery-control
    /// resource policy is created when a cluster is SHARED with another account, which
    /// happens outside this API, so this is where such an attachment enters the store (and
    /// what this crate's tests attach through). The read is the only thing this model
    /// serves.
    pub fn attach_resource_policy(&mut self, cluster_arn: &str, policy: &str) -> bool {
        if !self.clusters.contains_key(cluster_arn) {
            return false;
        }
        self.resource_policies
            .insert(cluster_arn.to_string(), policy.to_string());
        true
    }

    /// Forget the policy attached to the cluster `cluster_arn` names, so a policy does not
    /// outlive the cluster it was attached to. Called by the delete of a cluster.
    pub fn detach_resource_policy(&mut self, cluster_arn: &str) {
        self.resource_policies.remove(cluster_arn);
    }

    /// The tags stored on the resource `arn` names, whatever kind of resource it is, or
    /// `None` when this store holds no resource under that ARN.
    ///
    /// The tagging operations address a resource by ARN alone, so the ARN is resolved
    /// against every kind of resource stored here: each record keeps its own tag set,
    /// which is what a create's `Tags` filled and what the tag operations read and write.
    pub fn tags_of(&self, arn: &str) -> Option<&BTreeMap<String, String>> {
        if let Some(record) = self.clusters.get(arn) {
            return Some(&record.tags);
        }
        if let Some(record) = self.control_panels.get(arn) {
            return Some(&record.tags);
        }
        if let Some(record) = self.routing_controls.get(arn) {
            return Some(&record.tags);
        }
        self.safety_rules.get(arn).map(|record| &record.tags)
    }

    /// The same tag set, for a caller that writes it ([`tags_of`] is the read).
    ///
    /// [`tags_of`]: Store::tags_of
    pub fn tags_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        if let Some(record) = self.clusters.get_mut(arn) {
            return Some(&mut record.tags);
        }
        if let Some(record) = self.control_panels.get_mut(arn) {
            return Some(&mut record.tags);
        }
        if let Some(record) = self.routing_controls.get_mut(arn) {
            return Some(&mut record.tags);
        }
        self.safety_rules.get_mut(arn).map(|record| &mut record.tags)
    }
}

/// A `ClientToken` is scoped to the operation that honoured it, so the same token on
/// two different creates is two independent tokens.
fn token_key(operation: &str, token: &str) -> String {
    format!("{operation}#{token}")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsRoute53recoverycontrolconfigRoute53recoverycontrolconfigState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsRoute53recoverycontrolconfigRoute53recoverycontrolconfigState>)
}

/// The noun a cluster is named by in a not-found diagnosis ([`not_found_message`]).
pub const CLUSTER_NOUN: &str = "cluster";

/// The noun a control panel is named by in a not-found diagnosis.
pub const CONTROL_PANEL_NOUN: &str = "control panel";

/// The noun a routing control is named by in a not-found diagnosis.
pub const ROUTING_CONTROL_NOUN: &str = "routing control";

/// The noun a safety rule is named by in a not-found diagnosis.
pub const SAFETY_RULE_NOUN: &str = "safety rule";

/// The policy document a resource with NO policy attached to it reports.
///
/// `GetResourcePolicy` answers such a resource with the empty JSON policy document rather
/// than with no document at all: the model bounds `__policy` at `length 2..10240`
/// (`smithy_query(query="operation",operation="GetResourcePolicy")`), and two characters is
/// exactly this document, the shortest one the member can carry.
pub const EMPTY_RESOURCE_POLICY: &str = "{}";

/// The noun a resource whose kind the request does not say is named by in a not-found
/// diagnosis: what the tagging operations' `ResourceArn` is documented as, "the resource
/// that's tagged", when the ARN names no kind this service stores.
pub const RESOURCE_NOUN: &str = "resource";

/// The `ResourceNotFoundException$Message` for a request whose ARN resolves to no
/// resource of this service.
///
/// Route 53 ARC words every such refusal as the one fixed sentence
/// `No record corresponding to <noun> Arn(<arn>)`: the kind of resource that was looked
/// up, and the ARN the request asked for, echoed unchanged. Nothing else in it varies,
/// so every lookup in this crate builds its 404 message here rather than phrasing its
/// own.
pub fn not_found_message(noun: &str, arn: &str) -> String {
    format!("No record corresponding to {noun} Arn({arn})")
}

/// The `ResourceNotFoundException$Message` `DescribeRoutingControl` answers an ARN
/// resolving to no stored routing control with.
///
/// This one read does not state the [`not_found_message`] sentence the cluster, the control
/// panel and the safety rule lookups answer. Its recorded refusal is
/// `Routing control <id> does not exist in control panel <control panel id>`, where the
/// control is named by the id path its ARN nests — its control panel's id immediately
/// followed by its own, with no separator between them — and the panel by its id. Both ids
/// come from the ARN the REQUEST carried, so the sentence is a template: two replays of the
/// same recorded call, against freshly minted ids, are answered with each run's own ids.
///
/// `DeleteRoutingControl` is NOT worded this way: it states the shared sentence, which is
/// what its own recorded refusal carries. Each operation of this resource kind words its
/// own, so neither is derived from the other, and the two differ in which ids they name as
/// well as in their fixed text — confirmed by replaying the recorded refusals one handler
/// at a time.
///
/// The run-together ids are the service's own wording, NOT a typo to tidy up: separating
/// them makes the recorded refusal diverge.
///
/// An ARN that nests no routing control inside a control panel leaves the sentence no
/// control panel to name, so it falls back to [`not_found_message`] — the sentence every
/// other unresolvable ARN of this service is refused with.
pub fn routing_control_describe_not_found_message(arn: &str) -> String {
    let Some((control_panel_id, routing_control_id)) = nested_routing_control_ids(arn) else {
        return not_found_message(ROUTING_CONTROL_NOUN, arn);
    };
    format!(
        "Routing control {control_panel_id}{routing_control_id} does not exist in control panel \
         {control_panel_id}"
    )
}

/// The `ResourceNotFoundException$Message` `UpdateRoutingControl` answers an ARN resolving
/// to no stored routing control with.
///
/// The update's recorded refusal states its own sentence rather than the read's: the fixed
/// text `not found in`, with the routing control's own id before it — and only its own, not
/// the id path the read names — and its control panel's id after it. Both ids come from the
/// ARN the REQUEST carried, never from any one answer.
///
/// The missing space between the control's id and `not found in` is the service's own
/// wording, NOT a typo to tidy up: adding one, or naming the control by the read's id path,
/// makes the recorded refusal diverge. Each was checked against the recording on its own.
///
/// An ARN that nests no routing control falls back to [`not_found_message`], for the same
/// reason as the read's sentence: there is then no control panel to name.
pub fn routing_control_update_not_found_message(arn: &str) -> String {
    let Some((control_panel_id, routing_control_id)) = nested_routing_control_ids(arn) else {
        return not_found_message(ROUTING_CONTROL_NOUN, arn);
    };
    format!("{routing_control_id}not found in {control_panel_id}")
}

/// The `<type>/<id>` pairs the resource path `resource` spells, in order.
///
/// A nested resource is appended to its parent's resource field, so a resource path's
/// segments alternate `<type>/<id>`: a top-level resource's path is one pair
/// (`cluster/<id>`), and a nested one's is its parent's pair followed by its own
/// (`controlpanel/<id>/routingcontrol/<id>`) — the paths every create of this service mints
/// ([`Store::mint_id`] appends the new id to its parent's ARN).
///
/// The path is reported exactly as it is spelled, with no judgement passed on it: a
/// trailing type that no id follows — a path with an odd number of segments — is a pair
/// whose id is `None`, and an empty segment is an empty string. What a reader makes of
/// those is the reader's own, so the three that read this alternation
/// ([`nested_routing_control_ids`], [`ResourceKind::of`] and [`noun_for_arn`]) share the
/// segment reading and keep their own mappings and tolerances.
fn resource_path_pairs<'a>(
    resource: &'a str,
) -> impl Iterator<Item = (&'a str, Option<&'a str>)> + 'a {
    let mut segments = resource.split('/');
    ::std::iter::from_fn(move || {
        let resource_type = segments.next()?;
        Some((resource_type, segments.next()))
    })
}

/// The `(control panel id, routing control id)` an ARN nesting a routing control inside a
/// control panel carries, or `None` for an ARN that nests no routing control.
fn nested_routing_control_ids(arn: &str) -> Option<(&str, &str)> {
    let parsed = ::service_common::arn::parse(arn)?;
    // Such an ARN carries its control panel's pair and then its own, and nothing else.
    let mut pairs = resource_path_pairs(parsed.resource);
    let ("controlpanel", Some(control_panel_id)) = pairs.next()? else {
        return None;
    };
    let ("routingcontrol", Some(routing_control_id)) = pairs.next()? else {
        return None;
    };
    if pairs.next().is_some() {
        return None;
    }
    Some((control_panel_id, routing_control_id))
}

/// The name a cluster is named by where a request REFERENCES one it must attach to
/// ([`does_not_exist_message`]) or owns dependents of ([`cannot_delete_message`]).
///
/// Route 53 ARC names the KIND of resource in those sentences, in the title case it
/// writes them with (`Cannot delete a Cluster with non-default Control Panels.`), rather
/// than the lower-case prose noun a 404 uses.
pub const CLUSTER_RESOURCE: &str = "Cluster";

/// The name a control panel is named by in those same refusals.
pub const CONTROL_PANEL_RESOURCE: &str = "Control Panel";

/// The name a routing control is named by in those same refusals.
pub const ROUTING_CONTROL_RESOURCE: &str = "Routing Control";

/// The name a safety rule is named by in those same refusals.
pub const SAFETY_RULE_RESOURCE: &str = "Safety Rule";

/// The namespace this service's IAM actions are published under: the model's
/// `arnNamespace`, which is also its endpoint prefix
/// (`smithy_query(query="service_info")`) and so is NOT [`ARN_SERVICE`], the namespace its
/// RESOURCE ARNs carry.
pub const IAM_ACTION_NAMESPACE: &str = "route53-recovery-control-config";

/// The `ValidationException$Message` for a caller-supplied ARN whose SYNTAX is not an
/// ARN's at all.
///
/// Route 53 ARC reads such a value as a fact about the request rather than about the
/// account's state: the fixed clause `ARN format is invalid: ` followed by the value the
/// request sent, echoed exactly as it arrived, and closed by a full stop. That echoed
/// value is the sentence's only variable part.
pub fn invalid_arn_format_message(arn: &str) -> String {
    format!("ARN format is invalid: {arn}.")
}

/// Refuse a caller-supplied `arn` that is not a well-formed ARN, before anything resolves
/// it.
///
/// A value whose syntax is not an ARN's addresses no resource in any account, so it can
/// only be a request the caller built wrongly: it is refused as malformed INPUT
/// ([`invalid_arn_format_message`], `ValidationException`/400) and never as an absent
/// resource, which is a statement about what this account holds and is reserved for a
/// well-formed ARN that holds nothing ([`not_found_message`], 404).
///
/// The syntax is the tree's one ARN parse ([`::service_common::arn::parse`]), so this
/// service cannot disagree with another about what an ARN is: six colon-separated fields
/// led by `arn`, with a non-empty partition, vendor and resource. An empty Region and an
/// empty account are well formed — this service's own resource ARNs carry an empty Region
/// ([`ARN_REGION`]) — so neither is refused here.
pub fn read_arn_format(arn: &str) -> Result<(), String> {
    if ::service_common::arn::parse(arn).is_none() {
        return Err(invalid_arn_format_message(arn));
    }
    Ok(())
}

/// The `ValidationException$Message` for a caller-supplied ARN whose RESOURCE PATH is not
/// written the way this service writes a resource path.
///
/// Route 53 ARC reads such a value before it reads what KIND of resource the path names:
/// a path it cannot take apart into `<type>/<id>` pairs at all is a fact about the ARN's
/// FORM, worded as the fixed clause `invalid arn format ` followed by the value the request
/// sent, echoed exactly as it arrived. That echoed value is the sentence's only variable
/// part, and nothing closes it.
pub fn invalid_arn_path_message(arn: &str) -> String {
    format!("invalid arn format {arn}")
}

/// Refuse a caller-supplied `arn` whose resource path is not a run of whole `<type>/<id>`
/// pairs, before the kind of resource it names is read.
///
/// The stage between [`read_arn_format`] and the KIND reading ([`read_arn_naming`]): a
/// resource of this service is addressed by a path of whole pairs (`cluster/<id>`,
/// `controlpanel/<id>/routingcontrol/<id>`), so a path carrying a type no id follows, a
/// trailing segment beyond the pairs, or an empty segment cannot be taken apart into the
/// pairs every reading of a path here walks ([`resource_path_pairs`]) — whatever kind it
/// might otherwise have named. That is a defect in the ARN's FORM, so it is refused as
/// malformed INPUT under the form clause ([`invalid_arn_path_message`],
/// `ValidationException`/400), where a path that IS whole pairs and names another KIND of
/// resource is refused under the kind clause ([`malformed_arn_message`]).
///
/// A value that is not an ARN at all never reaches this stage ([`read_arn_format`] refuses
/// it first), so one that does not parse is passed through here rather than refused twice.
pub fn read_arn_resource_path(arn: &str) -> Result<(), String> {
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return Ok(());
    };
    let whole_pairs = resource_path_pairs(parsed.resource).all(|(resource_type, id)| {
        !resource_type.is_empty() && id.is_some_and(|id| !id.is_empty())
    });
    if whole_pairs {
        return Ok(());
    }
    Err(invalid_arn_path_message(arn))
}

/// The kinds of resource this service stores, as the resource path of an ARN names them.
///
/// A resource of this service is addressed by an ARN whose resource path spells the KIND it
/// names: a cluster and a control panel are top-level (`cluster/<id>`,
/// `controlpanel/<id>`), and a routing control and a safety rule are nested inside their
/// control panel (`controlpanel/<id>/routingcontrol/<id>`, `…/safetyrule/<id>`) — the paths
/// every create of this service mints ([`Store::mint_id`] appends the id to its parent's
/// ARN).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    /// A cluster.
    Cluster,
    /// A control panel.
    ControlPanel,
    /// A routing control, nested inside its control panel.
    RoutingControl,
    /// A safety rule, nested inside its control panel.
    SafetyRule,
}

impl ResourceKind {
    /// The resource-path TYPE segments an ARN of this kind carries, in order.
    const fn path_types(self) -> &'static [&'static str] {
        match self {
            Self::Cluster => &["cluster"],
            Self::ControlPanel => &["controlpanel"],
            Self::RoutingControl => &["controlpanel", "routingcontrol"],
            Self::SafetyRule => &["controlpanel", "safetyrule"],
        }
    }

    /// The kind of resource `arn` names, or `None` for a value that names none of them —
    /// one that is not an ARN at all, one of another vendor, and one whose resource path is
    /// not a path of this service.
    ///
    /// Read off the tree's one ARN parse ([`::service_common::arn::parse`]) and then off the
    /// resource path alone: the partition, the Region and the account say WHOSE resource an
    /// ARN names rather than WHICH KIND it is, so they take no part in it.
    #[must_use]
    pub fn of(arn: &str) -> Option<Self> {
        let parsed = ::service_common::arn::parse(arn)?;
        if parsed.vendor != ARN_SERVICE {
            return None;
        }
        // Every id names something, so a path of this service's is whole `<type>/<id>`
        // pairs and no segment of it is empty.
        let mut types: Vec<&str> = Vec::new();
        for (resource_type, id) in resource_path_pairs(parsed.resource) {
            let id = id?;
            if resource_type.is_empty() || id.is_empty() {
                return None;
            }
            types.push(resource_type);
        }
        EVERY_RESOURCE_KIND
            .iter()
            .copied()
            .find(|kind| kind.path_types() == types.as_slice())
    }
}

/// Every kind of resource this service stores, which is the set an ARN's resource path is
/// read against ([`ResourceKind::of`]).
pub const EVERY_RESOURCE_KIND: &[ResourceKind] = &[
    ResourceKind::Cluster,
    ResourceKind::ControlPanel,
    ResourceKind::RoutingControl,
    ResourceKind::SafetyRule,
];

/// The `ValidationException$Message` for a caller-supplied ARN whose resource path IS a run
/// of whole `<type>/<id>` pairs and does not name a resource of the kind the operation
/// addresses.
///
/// Route 53 ARC reads such a value as a fact about the request rather than about the
/// account's state — the ARN cannot address the kind of resource the operation acts on,
/// whatever this account holds — and words it as the fixed clause `Malformed Arn ` followed
/// by the value the request sent, echoed exactly as it arrived. That echoed value is the
/// sentence's only variable part, and nothing closes it.
pub fn malformed_arn_message(arn: &str) -> String {
    format!("Malformed Arn {arn}")
}

/// Refuse a caller-supplied `arn` that does not name a resource of one of the kinds
/// `addressed`, before anything resolves it.
///
/// The stage between [`read_arn_resource_path`] and the lookup, for an ARN member that names
/// a resource of a particular KIND — the one an operation addresses, the parent a create
/// attaches to, or the resource a list is scoped by: an ARN whose resource path names
/// another kind of resource — or no resource of this service at all — names nothing such a
/// member could stand for however the account's state looks, so it is refused as malformed
/// INPUT ([`malformed_arn_message`], `ValidationException`/400) rather than as an absent
/// resource. The not-found class ([`not_found_message`] and the sentences the routing
/// control's own operations state) stays with an ARN of a kind the operation addresses that
/// holds nothing, which is a statement about what this account holds.
///
/// The two readings of the value's FORM come first and state their own clauses: a value that
/// is not an ARN at all ([`read_arn_format`]) and an ARN whose resource path is not a run of
/// whole `<type>/<id>` pairs ([`read_arn_resource_path`]) — neither can be read as naming a
/// kind, so neither reaches the clause above.
///
/// An operation that addresses a resource of ANY kind this service holds — the tagging
/// surface and the resource-policy read, whose `ResourceArn` is documented as "the resource
/// that's tagged" rather than as one kind of resource — names no kind here: it resolves the
/// ARN whatever path it carries, so an ARN that resolves to nothing is the not-found it has
/// always been ([`read_resource_arn`]).
pub fn read_arn_naming(arn: &str, addressed: &[ResourceKind]) -> Result<(), String> {
    read_arn_format(arn)?;
    read_arn_resource_path(arn)?;
    if ResourceKind::of(arn).is_some_and(|kind| addressed.contains(&kind)) {
        return Ok(());
    }
    Err(malformed_arn_message(arn))
}

/// Why a caller-supplied ARN is refused before the handler resolves it, in the order the
/// two stages of [`read_resource_arn`] take them.
#[derive(Debug)]
pub enum ArnRefused {
    /// The value cannot be read as an ARN the member stands for: `ValidationException`
    /// (400) carrying this sentence — the syntax clause
    /// ([`invalid_arn_format_message`]), the resource-path clause
    /// ([`invalid_arn_path_message`]) or the kind clause ([`malformed_arn_message`]),
    /// whichever reading refused it.
    Malformed(String),
    /// The ARN is well formed and names ANOTHER account: `AccessDeniedException` (403).
    Denied(AccessDeniedException),
}

impl ArnRefused {
    /// This refusal as ONE operation's modelled error, built by that operation's own
    /// variant constructors.
    ///
    /// Which shape states each class is the same for every operation — a malformed value
    /// is wrong INPUT (400) and another account's ARN is a denial (403) — so the mapping
    /// lives here rather than being written out at each call site.
    pub fn lifted<E>(
        self,
        validation: impl FnOnce(ValidationException) -> E,
        denied: impl FnOnce(AccessDeniedException) -> E,
    ) -> E {
        match self {
            Self::Malformed(message) => validation(ValidationException { message }),
            Self::Denied(denial) => denied(denial),
        }
    }
}

/// The whole gate an operation passes a caller-supplied ARN through before resolving it:
/// its FORM first ([`read_arn_format`]), then whose it is ([`authorize_resource_arn`]).
///
/// The order is forced by what each stage reads: no account can be read out of a value
/// that is not an ARN, so the syntax is decided first, and only a well-formed ARN has an
/// owner to compare the caller against. An operation lifts each arm into its own modelled
/// shape ([`ArnRefused::lifted`]), so every operation of this service that takes such an
/// ARN refuses the two classes alike.
pub fn read_resource_arn(action: &str, arn: &str) -> Result<(), ArnRefused> {
    read_arn_format(arn).map_err(ArnRefused::Malformed)?;
    authorize_resource_arn(action, arn).map_err(ArnRefused::Denied)
}

/// [`read_resource_arn`] for an ARN member that names a resource of one of the kinds
/// `addressed`: its FORM, then the KIND of resource it names ([`read_arn_naming`]), then
/// whose it is ([`authorize_resource_arn`]).
///
/// Both syntactic readings come before the question of whose the ARN is, for the same
/// reason the form does: an ARN that cannot name the kind of resource the member stands for
/// names nothing to authorize the caller against. Which kinds a member admits is the
/// member's own — the kind of resource the operation reads, writes, deletes, scopes itself
/// by, or attaches the resource it creates to — and nothing else differs from
/// [`read_resource_arn`], which is what an operation taking a resource of ANY kind keeps,
/// so one refusal cannot be worded two ways.
pub fn read_resource_arn_naming(
    action: &str,
    arn: &str,
    addressed: &[ResourceKind],
) -> Result<(), ArnRefused> {
    read_arn_naming(arn, addressed).map_err(ArnRefused::Malformed)?;
    authorize_resource_arn(action, arn).map_err(ArnRefused::Denied)
}

/// Refuse a request that names `arn` when that ARN belongs to another account.
///
/// Whether the caller may act on a resource is decided from the REQUEST alone — the
/// principal that signed it, the action it asked for and the ARN it named — so it is
/// decided before the ARN is resolved: a caller who may not act on another account's
/// resource never learns from the answer whether one is stored under it. Every operation
/// that takes a caller-supplied ARN of this service's resources asks here first, through
/// [`read_resource_arn`], with its own modelled name as `action`, and lifts the payload
/// into its own `AccessDeniedException` (403).
///
/// `Ok` means only that the ARN names no OTHER account: an ARN of the caller's own
/// account, and a well-formed ARN whose account field is empty, are both left to the
/// lookup the handler goes on to do, which is what refuses them. A value that is not a
/// well-formed ARN never reaches this stage — [`read_resource_arn`] refuses it as
/// malformed input first, because an ARN no account can be read out of addresses nothing
/// to authorize.
pub fn authorize_resource_arn(action: &str, arn: &str) -> Result<(), AccessDeniedException> {
    // The tree's one ARN parse, so this service cannot disagree with another about which
    // account an ARN names.
    let account = ::service_common::arn::parse(arn).map(|parsed| parsed.account);
    let Some(account) = account.filter(|account| !account.is_empty()) else {
        return Ok(());
    };
    if account == ::engine::emulator_account_id() {
        return Ok(());
    }
    Err(AccessDeniedException {
        message: ::service_common::iam_authorization::not_authorized_by_resource_policy(
            &::service_common::caller_principal::ambient_user_arn(),
            &format!("{IAM_ACTION_NAMESPACE}:{action}"),
            arn,
        ),
    })
}

/// The `ValidationException$Message` for a create request that names a resource it would
/// attach to and that this service does not hold.
///
/// Such a request never resolves to a resource of its own, so it is refused by its
/// INPUT, naming the kind of resource it referenced and the ARN it sent:
/// `<Resource> <arn> does not exist.`
pub fn does_not_exist_message(resource: &str, arn: &str) -> String {
    format!("{resource} {arn} does not exist.")
}

/// The `ValidationException$Message` for a delete request against a resource that still
/// owns the dependents named by `dependents`.
///
/// `Cannot delete a <Resource> with <dependents>.` — the kind of resource the request
/// addressed, and the kind of children that keep it alive.
pub fn cannot_delete_message(resource: &str, dependents: &str) -> String {
    format!("Cannot delete a {resource} with {dependents}.")
}

/// The dependents a cluster cannot be deleted while it still owns: the control panels a
/// caller created in it, as opposed to the default panel that lives and dies with it.
pub const NON_DEFAULT_CONTROL_PANEL_DEPENDENTS: &str = "non-default Control Panels";

/// The dependents a cluster or a control panel cannot be deleted while it still owns.
pub const ROUTING_CONTROL_DEPENDENTS: &str = "Routing Controls";

/// The dependents a cluster, a control panel or a routing control cannot be deleted while
/// the rules are still stored: the rules stored under the panel the delete addresses, the
/// rules stored under any panel of the cluster it addresses — the default panel the
/// cluster is removed together with included — and, for a routing control, the rules that
/// still name it.
pub const SAFETY_RULE_DEPENDENTS: &str = "Safety Rules";

/// The `ValidationException$Message` for a create or rename whose name is already taken
/// inside the parent that scopes it.
///
/// `A <resource> with the specified name already exists: <existing id>, <name>` — the
/// kind of resource the name belongs to, written as the lower-case prose noun of the
/// title-case `*_RESOURCE` constant, then the SERVER-CHOSEN id of the resource that
/// already holds the name ([`resource_id`] of its stored ARN), then the name the request
/// asked for, verbatim. The colliding resource is named by its own id, not by the parent
/// the name is scoped to, so a caller can read out of the refusal which stored resource
/// took the name as well as which name it asked for. No full stop: the sentence ends with
/// the requested name.
pub fn already_exists_message(resource: &str, existing_id: &str, name: &str) -> String {
    format!(
        "A {} with the specified name already exists: {existing_id}, {name}",
        resource.to_lowercase()
    )
}

/// The server-chosen id of the resource `arn` names: the last segment of its resource
/// path, which every create of this service mints with [`Store::mint_id`] and appends to
/// its parent's ARN.
///
/// A value no id can be read out of — one carrying no `/` at all — is its own id, so a
/// refusal that names a resource always names something.
pub fn resource_id(arn: &str) -> &str {
    arn.rsplit_once('/').map_or(arn, |(_, id)| id)
}

/// The `ValidationException$Message` for a delete request against the resource a parent
/// is created with and deleted with.
///
/// `Cannot delete a default <Resource>.` — the [`cannot_delete_message`] family, for the
/// refusal whose reason is what the resource IS rather than what it still owns.
pub fn cannot_delete_default_message(resource: &str) -> String {
    format!("Cannot delete a default {resource}.")
}

/// The `ValidationException$Message` for a request that must carry exactly ONE rule and
/// carries both kinds of rule.
///
/// Route 53 ARC words this refusal as one fixed sentence, with no part taken from the
/// request: not the member names, not the rule's name, not the control panel it would
/// have been created in.
///
/// A request carrying NEITHER kind names no resource for the front door ahead of these
/// operations to authorize the call against, so that layer refuses it first — its own HTTP
/// 401 `UnauthorizedException`, not this sentence
/// ([`crate::service`]'s authorization-target stage).
pub const INVALID_RULE_MESSAGE: &str = "Invalid Rule provided.";

/// The `ValidationException$Message` for an update that addresses a safety rule of the
/// OTHER kind than the update it carries.
///
/// `Safety Rule <arn> is a <stored> rule, not a <requested> rule.` — the rule the request
/// addressed, the kind it really is and the kind the update would have changed.
pub fn wrong_rule_kind_message(arn: &str, stored: &str, requested: &str) -> String {
    format!("{SAFETY_RULE_RESOURCE} {arn} is a {stored} rule, not a {requested} rule.")
}

/// The `ValidationException$Message` a value outside the set its enumerated type declares
/// is refused with, or `None` when the value is one of them.
///
/// Every handler of this service that STORES a member whose type the model enumerates
/// decides it here, against the set the model declares for that type
/// ([`crate::ops::types::NETWORK_TYPE_VALUES`], [`crate::ops::types::RULE_TYPE_VALUES`]) —
/// so the set, the separator the sentence lists it with, and the quoting of the value the
/// request sent are worded once, beside the other refusals those operations share, and no
/// two of them can say the same thing differently.
///
/// The sentence names the member, then every value it admits in the order the model
/// declares them, then the value the request sent, quoted so an empty or space-carrying
/// value is still visible in the refusal.
///
/// A caller does not normally see it: the request-body validator ahead of these operations
/// refuses a value outside an enumerated type's set with its own `BadRequestException`
/// (400) before a handler runs. It is the handlers' own decision about an input they must
/// not store, which is why it is worded, and decided, in one place.
pub fn enumerated_member_refusal(member: &str, declared: &[&str], value: &str) -> Option<String> {
    (!declared.contains(&value)).then(|| {
        format!(
            "{member} must be one of {}, got \"{value}\"",
            declared.join(", ")
        )
    })
}

/// The gate both operations that write a cluster's network — the create and the update —
/// decide `NetworkType` with ([`enumerated_member_refusal`]).
pub fn network_type_refusal(network_type: &str) -> Option<String> {
    enumerated_member_refusal("NetworkType", NETWORK_TYPE_VALUES, network_type)
}

/// The gate the operation that writes a safety rule's configuration decides
/// `RuleConfig$Type` with ([`enumerated_member_refusal`]): the member names how the rule's
/// controls are evaluated, so only a value the model declares for the enumerated `RuleType`
/// is one a stored rule can carry.
pub fn rule_type_refusal(rule_type: &str) -> Option<String> {
    enumerated_member_refusal("RuleType", RULE_TYPE_VALUES, rule_type)
}

/// A request's `Tags` map as the ordered map a record stores.
pub fn tags_map(tags: Option<std::collections::HashMap<String, String>>) -> BTreeMap<String, String> {
    tags.unwrap_or_default().into_iter().collect()
}

/// The most tags one resource carries at once.
///
/// AWS's tag restrictions state a maximum of 50 user-created tags per resource, so a
/// request that would leave a resource holding more is out of range
/// ([`too_many_tags_message`]). It also bounds caller-driven growth of the store, the
/// same reason the resource ceilings above exist.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The longest tag KEY a resource holds.
///
/// AWS's tag restrictions state a maximum key length of 128 characters. The model puts no
/// `@length` on the map's key, which targets the service's unconstrained `__string`
/// (`smithy_query(query="shape",shape="__mapOf__stringMin0Max256PatternS")`), so this is
/// where that bound is applied; a tag VALUE is already bounded to 256 characters by the
/// type the same map targets.
pub const MAX_TAG_KEY_LENGTH: usize = 128;

/// The `ValidationException$Message` for a tag key longer than [`MAX_TAG_KEY_LENGTH`].
///
/// States the limit and how long the key the request sent is; the key itself is not echoed,
/// so a refusal of an enormous key is not answered with it.
pub fn tag_key_too_long_message(length: usize) -> String {
    format!(
        "A tag key may be at most {MAX_TAG_KEY_LENGTH} characters; this request carries one of \
         {length}."
    )
}

/// The `ValidationException$Message` for a tag request that would push a resource past
/// [`MAX_TAGS_PER_RESOURCE`].
///
/// Names the limit and the number the resource would be left holding, both as the
/// request and the stored resource decide them.
pub fn too_many_tags_message(resulting: usize) -> String {
    format!(
        "A resource may carry at most {MAX_TAGS_PER_RESOURCE} tags; this request would leave \
         it with {resulting}."
    )
}

/// The `ValidationException$Message` a request's tag KEYS break [`MAX_TAG_KEY_LENGTH`]
/// with, or `None` when every key is within it.
///
/// The longest offending key decides the number the refusal states, so the sentence is the
/// same whichever order a map's keys arrive in.
pub fn tag_keys_refusal<'a>(keys: impl IntoIterator<Item = &'a str>) -> Option<String> {
    keys.into_iter()
        .map(|key| key.chars().count())
        .filter(|length| *length > MAX_TAG_KEY_LENGTH)
        .max()
        .map(tag_key_too_long_message)
}

/// The `ValidationException$Message` a tag set of `resulting` tags breaks
/// [`MAX_TAGS_PER_RESOURCE`] with, or `None` when it is within it.
///
/// `resulting` is the number of tags the resource would be left HOLDING, which is what the
/// bound is on: the merge of the request's keys into the stored ones on the tag path, and
/// the request's own map on a create path, where the resource starts out carrying nothing.
pub fn tag_count_refusal(resulting: usize) -> Option<String> {
    (resulting > MAX_TAGS_PER_RESOURCE).then(|| too_many_tags_message(resulting))
}

/// The `ValidationException$Message` a `Tags` member carried by a CREATE request breaks
/// either tag bound with, or `None` when the set it would store is within both.
///
/// A create stores the request's map as the whole tag set of a new resource, so the set the
/// resource would be left holding is that map itself and both bounds this crate applies —
/// [`MAX_TAG_KEY_LENGTH`] and [`MAX_TAGS_PER_RESOURCE`] — are decided from the request
/// alone, before anything is written. Applying them here is what keeps a created resource
/// inside the same ceiling [`crate::ops::tag_resource`] refuses to cross afterwards, so no
/// stored resource can be past a bound its own tag path would never let it reach.
pub fn create_tags_refusal(
    tags: Option<&std::collections::HashMap<String, String>>,
) -> Option<String> {
    let tags = tags?;
    tag_keys_refusal(tags.keys().map(String::as_str)).or_else(|| tag_count_refusal(tags.len()))
}

/// The noun a request that resolved `arn` to no resource names the kind it looked for
/// by, read from the ARN itself.
///
/// The operations that address ONE kind of resource know the noun from the member they
/// took; the tagging operations take any of this service's resource ARNs, so the kind
/// comes from the ARN's own resource field — `cluster/<id>`, `controlpanel/<id>`,
/// `controlpanel/<id>/routingcontrol/<id>`, `controlpanel/<id>/safetyrule/<id>`, as the
/// create handlers mint them. A value that is not an ARN of one of those kinds is named
/// by the kind-agnostic [`RESOURCE_NOUN`].
pub fn noun_for_arn(arn: &str) -> &'static str {
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return RESOURCE_NOUN;
    };
    // The kind is the LAST type the path names, whatever does or does not follow it.
    let kind = resource_path_pairs(parsed.resource)
        .last()
        .map_or("", |(resource_type, _id)| resource_type);
    match kind {
        "cluster" => CLUSTER_NOUN,
        "controlpanel" => CONTROL_PANEL_NOUN,
        "routingcontrol" => ROUTING_CONTROL_NOUN,
        "safetyrule" => SAFETY_RULE_NOUN,
        _ => RESOURCE_NOUN,
    }
}

/// Wall-clock nanoseconds since the epoch, used only to seed the id counter.
fn now_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
        | 1
}

/// SplitMix64: a bijection on `u64`, so advancing the id counter through it never
/// revisits a value before the counter wraps.
fn splitmix64(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changing a cluster's network type makes its deployment due again; requesting the
    /// network it is already on writes nothing. The published endpoints follow the
    /// address this emulator is reachable at either way, so the transition leaves them
    /// alone.
    #[test]
    fn setting_the_network_type_redeploys_only_when_it_changes() {
        let arn = "arn:aws:route53-recovery-control::000000000000:cluster/abc";
        // The base this emulator is reachable at, as `OperationContext::endpoint`
        // reports it to a handler.
        let base = "https://127.0.0.1:9297";
        // Rows: every ordered pair of the values `NetworkType` declares
        // (`smithy_query(query="shape",shape="NetworkType")` -> IPV4 | DUALSTACK).
        for from in ["IPV4", "DUALSTACK"] {
            for to in ["IPV4", "DUALSTACK"] {
                let case = format!("{from} -> {to}");
                let mut record = ClusterRecord {
                    seq: 1,
                    arn: arn.to_string(),
                    name: "c".to_string(),
                    owner: "000000000000".to_string(),
                    network_type: from.to_string(),
                    home_region: "us-east-1".to_string(),
                    tags: BTreeMap::new(),
                    default_control_panel_arn: String::new(),
                    deploy_due: Instant::now(),
                };
                let was_due = record.deploy_due;

                let changed = record.set_network_type(to.to_string());

                assert_eq!(
                    changed,
                    from != to,
                    "case {case}: the record changes exactly when the network type does, \
                     got {changed}"
                );
                assert_eq!(
                    record.network_type, to,
                    "case {case}: expected the requested network type, got {}",
                    record.network_type
                );
                let published = record.to_cluster(base);
                let dialable = format!("{base}{}", cluster_endpoint_path(arn));
                assert_eq!(
                    endpoint_values(&published),
                    vec![dialable.clone(); CLUSTER_ENDPOINT_REGIONS.len()],
                    "case {case}: the published endpoints must stay the address the \
                     emulator is reachable at, naming this cluster, got {:?}",
                    endpoint_values(&published)
                );
                assert_eq!(
                    record.deploy_due > was_due,
                    from != to,
                    "case {case}: only a change re-deploys the cluster"
                );
            }
        }
    }

    /// The `Endpoint` of every entry of a projected cluster, in the order it reports
    /// them.
    fn endpoint_values(cluster: &Cluster) -> Vec<String> {
        cluster
            .cluster_endpoints
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|entry| entry.endpoint.clone().unwrap_or_default())
            .collect()
    }

    /// A record the capacity tests can store without going through a handler.
    fn routing_control(arn: &str) -> RoutingControlRecord {
        RoutingControlRecord {
            seq: 0,
            arn: arn.to_string(),
            control_panel_arn: "panel".to_string(),
            cluster_arn: "cluster".to_string(),
            name: arn.to_string(),
            owner: "000000000000".to_string(),
            tags: BTreeMap::new(),
            deploy_due: Instant::now(),
            health_check_sequence_number: FIRST_HEALTH_CHECK_SEQUENCE_NUMBER,
        }
    }

    /// The ledger never grows past its ceiling, however many tokens a caller spends,
    /// and what it keeps is the newest.
    #[test]
    fn the_idempotency_ledger_is_bounded_and_keeps_the_newest_tokens() {
        let mut state = Store::default();
        let total = MAX_IDEMPOTENCY_TOKENS + 25;
        for n in 0..total {
            state.remember_token("CreateCluster", Some(&format!("token-{n}")), "fp", "arn");
        }
        assert!(
            state.idempotency_len() <= MAX_IDEMPOTENCY_TOKENS,
            "case {total} tokens: the ledger must stay within {MAX_IDEMPOTENCY_TOKENS}, got {}",
            state.idempotency_len()
        );
        let newest = format!("token-{}", total - 1);
        assert_eq!(
            state.token_outcome("CreateCluster", Some(&newest), "fp"),
            TokenOutcome::Replay("arn".to_string()),
            "case newest token: it must still be remembered"
        );
        assert_eq!(
            state.token_outcome("CreateCluster", Some("token-0"), "fp"),
            TokenOutcome::Fresh,
            "case oldest token: it must have been evicted"
        );
    }

    /// Deleting a resource releases the tokens that created it, so a create/delete loop
    /// cannot accumulate ledger entries.
    #[test]
    fn deleting_a_resource_releases_its_tokens() {
        let mut state = Store::default();
        let panel = "arn:aws:route53-recovery-control::000000000000:controlpanel/p";
        let control = format!("{panel}/routingcontrol/r");
        state.remember_token("CreateControlPanel", Some("t-panel"), "fp", panel);
        state.remember_token("CreateRoutingControl", Some("t-control"), "fp", &control);
        assert_eq!(
            state.idempotency_len(),
            2,
            "case two tokens spent: both are remembered"
        );

        // The prefix form releases the panel's routing-control tokens with it.
        state.forget_tokens_for(panel);
        assert_eq!(
            state.idempotency_len(),
            0,
            "case panel deleted: every token naming it or a resource under it is released, \
             got {}",
            state.idempotency_len()
        );
        for (case, token) in [("panel", "t-panel"), ("routing control", "t-control")] {
            assert_eq!(
                state.token_outcome("CreateControlPanel", Some(token), "fp"),
                TokenOutcome::Fresh,
                "case released {case} token: it must no longer name a deleted resource"
            );
        }
    }

    /// The network-type gate both cluster writers share: a value the model declares is
    /// admitted, and every value outside the declared set is refused with one sentence,
    /// naming the whole set in the order the model DECLARES it — the same order the
    /// request-body validator's own clause lists it in — and quoting the value the request
    /// sent.
    #[test]
    fn the_network_type_gate_admits_the_declared_set_and_states_one_refusal() {
        // Rows: every value `NetworkType` declares, in the order it declares them
        // (`smithy_query(query="shape",shape="NetworkType")` -> IPV4 | DUALSTACK), then
        // four forms of a value outside that set — a plausible spelling the model omits, a
        // declared value in the wrong case, a declared value with other characters around
        // it, and the empty string.
        let declared = ["IPV4", "DUALSTACK"];
        let outside = ["IPV6", "ipv4", "DUALSTACK-ONLY", ""];

        for value in declared {
            let verdict = network_type_refusal(value);
            assert!(
                verdict.is_none(),
                "case declared {value:?}: a value the model declares is admitted, got \
                 {verdict:?}"
            );
        }

        for value in outside {
            let actual = network_type_refusal(value);
            let expected =
                Some(format!("NetworkType must be one of IPV4, DUALSTACK, got \"{value}\""));
            assert_eq!(
                actual, expected,
                "case outside the set {value:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every member of this service's inputs whose type the model ENUMERATES is
    /// decided by one shared gate before a handler stores it — each value the type declares
    /// is admitted, and every value outside the declared set is refused with one sentence
    /// naming the member, the whole set in the order the model declares it, and the value
    /// the request sent, quoted.
    #[test]
    fn every_enumerated_input_gate_admits_its_declared_set_and_states_one_refusal() {
        /// The shape of a gate: one enumerated input member decided from the request alone.
        type Gate = fn(&str) -> Option<String>;

        // Rows: every enumerated member this service's INPUTS carry
        // (`smithy_query(query="shape",shape="NetworkType,RuleType")` — `Status` is
        // declared for outputs only, so no input gate decides it), with the gate that
        // decides it and the set its refusal must list, restated here rather than read off
        // the constant the gate itself uses.
        let cases: [(&str, Gate, &str); 2] = [
            (
                "NetworkType",
                network_type_refusal as Gate,
                "IPV4, DUALSTACK",
            ),
            ("RuleType", rule_type_refusal as Gate, "ATLEAST, AND, OR"),
        ];

        for (member, gate, set) in cases {
            for value in set.split(", ") {
                let verdict = gate(value);
                assert!(
                    verdict.is_none(),
                    "case {member} declared {value:?}: a value the model declares is admitted, \
                     got {verdict:?}"
                );
            }

            // Four forms of a value outside the set, built from the declared set itself: a
            // declared value in the wrong case, a declared value with other characters
            // around it, a plausible spelling the model declares for no member at all, and
            // the empty string.
            let first = set.split(", ").next().unwrap_or_default();
            let outside = [
                first.to_lowercase(),
                format!("{first}-ONLY"),
                "NOTADECLAREDVALUE".to_string(),
                String::new(),
            ];
            for value in outside {
                let actual = gate(&value);
                let expected = Some(format!("{member} must be one of {set}, got \"{value}\""));
                assert_eq!(
                    actual, expected,
                    "case {member} outside the set {value:?}: expected {expected:?}, got \
                     {actual:?}"
                );
            }
        }
    }

    /// Each resource store reports itself full exactly at its ceiling, which is what the
    /// create handlers refuse past.
    #[test]
    fn a_resource_store_reports_itself_full_at_its_ceiling() {
        let mut state = Store::default();
        assert!(
            !state.routing_controls_full(),
            "case empty store: it is not full"
        );
        for n in 0..MAX_ROUTING_CONTROLS {
            let arn = format!("arn/{n}");
            state.routing_controls.insert(arn.clone(), routing_control(&arn));
            assert_eq!(
                state.routing_controls_full(),
                n + 1 >= MAX_ROUTING_CONTROLS,
                "case {} stored: full must flip only at {MAX_ROUTING_CONTROLS}",
                n + 1
            );
        }
        assert!(
            state.routing_controls_full(),
            "case {MAX_ROUTING_CONTROLS} stored: the store is full"
        );
    }
}
