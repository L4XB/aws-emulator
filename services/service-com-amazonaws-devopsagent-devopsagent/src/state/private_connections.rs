// SPDX-License-Identifier: CC0-1.0

//! The private-connection plane of this service: what a stored Private Connection is, the
//! statuses its asynchronous creation and deletion pass through, and the ARN it is tagged
//! under.
//!
//! A Private Connection is an account-scoped resource of this service named by the caller
//! (`PrivateConnectionName`, 3..30 of `^[a-z0-9]([a-z0-9-]*[a-z0-9])?$`), so the name IS the
//! identity every call on one is addressed by and two connections of one account cannot share
//! it.
//!
//! Neither its creation nor its deletion is finished when the call answers: `CreatePrivateConnection`
//! is documented "The creation is asynchronous and returns CREATE_IN_PROGRESS status" and
//! `DeletePrivateConnection` "The deletion is asynchronous and returns DELETE_IN_PROGRESS
//! status". So each call records the instant the transition it started falls DUE
//! ([`PRIVATE_CONNECTION_SETTLING_SPAN`]) and every later call materialises the transitions the
//! clock has already made due ([`ComAmazonawsDevopsagentDevopsagentState::settle_private_connections`])
//! before it reads or writes anything — nothing sleeps, and a caller that looks straight after
//! the create still sees the transient status the service answered it with.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::{
    caller_account_id, ComAmazonawsDevopsagentDevopsagentState, ARN_NAMESPACE,
    PRIVATE_CONNECTION_ARN_RESOURCE_TYPE,
};
use crate::ops::types::{
    CreatePrivateConnectionOutput, DescribePrivateConnectionOutput, PrivateConnectionSummary,
};

/// The `PrivateConnectionType` of a connection whose Resource Gateway this service manages:
/// the one a `serviceManaged` mode asks for.
///
/// Source: the model's `PrivateConnectionType` enum (`SELF_MANAGED` | `SERVICE_MANAGED`) read
/// against `PrivateConnectionMode`'s two members — "Service manages the Resource Gateway
/// lifecycle" and "Caller manages their own resource configuration".
pub const PRIVATE_CONNECTION_TYPE_SERVICE_MANAGED: &str = "SERVICE_MANAGED";

/// The `PrivateConnectionType` of a connection whose resource configuration the CALLER
/// manages: the one a `selfManaged` mode asks for; see
/// [`PRIVATE_CONNECTION_TYPE_SERVICE_MANAGED`].
pub const PRIVATE_CONNECTION_TYPE_SELF_MANAGED: &str = "SELF_MANAGED";

/// The `PrivateConnectionStatus` a connection that is up is reported in — the status its
/// asynchronous creation settles at, and the one in which the connection serves.
pub const PRIVATE_CONNECTION_STATUS_ACTIVE: &str = "ACTIVE";

/// The `PrivateConnectionStatus` a created connection is reported in until its creation
/// settles: "The creation is asynchronous and returns CREATE_IN_PROGRESS status"
/// (`CreatePrivateConnection`).
pub const PRIVATE_CONNECTION_STATUS_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// The `PrivateConnectionStatus` a deleted connection is reported in until it is removed: "The
/// deletion is asynchronous and returns DELETE_IN_PROGRESS status"
/// (`DeletePrivateConnection`).
pub const PRIVATE_CONNECTION_STATUS_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// The `ResourceConfigDnsResolution` a service-managed connection that asks for none takes.
///
/// Cited: `ServiceManagedInput$dnsResolution` is documented "DNS resolution mode for the
/// resource gateway. Defaults to PUBLIC when not set", so a connection created without it is
/// reported in that mode rather than with no mode at all.
pub const PRIVATE_CONNECTION_DEFAULT_DNS_RESOLUTION: &str = "PUBLIC";

/// How long this emulator holds a Private Connection's asynchronous creation and deletion
/// open.
///
/// CHOSEN, the model stating no duration: the transition is one the CLOCK owes, so it is
/// recorded as a due instant and materialised by the first call past it rather than waited
/// for. The span is never zero, so a caller that reads the connection straight after the
/// create still observes the `CREATE_IN_PROGRESS` the service answered it with.
pub const PRIVATE_CONNECTION_SETTLING_SPAN: Duration = Duration::from_secs(3);

/// The most Private Connections this emulator stores for the account before
/// `CreatePrivateConnection` answers its modelled `ServiceQuotaExceededException`.
///
/// CHOSEN, like this service's other bounds: the model states no connection quota, so this is
/// what keeps the store a caller can grow bounded.
pub const MAX_PRIVATE_CONNECTIONS: usize = 100;

/// The ARN of one Private Connection, in the partition and region the request was signed for
/// and the account the request is served in.
///
/// Built from the same constants the tag plane resolves a `resourceArn` against
/// ([`PRIVATE_CONNECTION_ARN_RESOURCE_TYPE`]), so an ARN this service reports is one it
/// accepts back as input — the modelled `resourceArn` pattern of the tagging surface admits
/// exactly `private-connection/<name>` beside the other two resource types.
#[must_use]
pub fn private_connection_arn(region: &str, name: &str) -> String {
    let account_id = caller_account_id();
    let partition = super::ARN_PARTITION;
    format!(
        "arn:{partition}:{ARN_NAMESPACE}:{region}:{account_id}:\
         {PRIVATE_CONNECTION_ARN_RESOURCE_TYPE}/{name}"
    )
}

/// The refusal message an operation addressed to one Private Connection answers with when the
/// `name` it was given names none.
///
/// The fixed text is "Private connection '" + "' not found"; the single variable part is the
/// name, taken verbatim from the request and quoted as the service quotes it. Carried with the
/// modelled `ResourceNotFoundException` (HTTP 404) every call on a connection declares.
#[must_use]
pub fn private_connection_not_found_message(name: &str) -> String {
    format!("Private connection '{name}' not found")
}

/// The refusal message a create answers with when the name it asks for is already taken by a
/// connection configured differently: the same quoting, stating that the name is in use.
#[must_use]
pub fn private_connection_exists_message(name: &str) -> String {
    format!("Private connection '{name}' already exists")
}

/// The refusal message a create that would take the account past [`MAX_PRIVATE_CONNECTIONS`]
/// answers with: the quota that was exceeded, worded as this service words its other quota
/// refusals.
#[must_use]
pub fn private_connection_quota_message() -> String {
    format!(
        "The request would exceed the maximum number of private connections \
         ({MAX_PRIVATE_CONNECTIONS}) for this account"
    )
}

/// A persisted Private Connection.
///
/// The configuration is held AS THE CALLER SUPPLIED IT, so what a read reports is what the
/// connection was created with; what this service decides about one is its `type` (the mode the
/// create named), its DNS resolution mode when the create named none, and the status its
/// asynchronous transitions are at.
#[derive(Debug, Clone)]
pub struct PrivateConnectionRecord {
    pub name: String,
    /// `SERVICE_MANAGED` or `SELF_MANAGED`, from the mode the create named.
    pub connection_type: String,
    /// The members a SERVICE-MANAGED connection carries, from its `serviceManaged` mode.
    pub host_address: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_ids: Vec<String>,
    pub security_group_ids: Vec<String>,
    pub ip_address_type: Option<String>,
    pub ipv4_addresses_per_eni: Option<i32>,
    pub port_ranges: Vec<String>,
    /// The resource configuration a SELF-MANAGED connection names, from its `selfManaged`
    /// mode.
    pub resource_configuration_id: Option<String>,
    /// The certificate the create supplied, if any. Held so the connection keeps what it was
    /// created with; nothing here reads inside it, so no expiry is reported for it.
    pub certificate: Option<String>,
    pub dns_resolution: Option<String>,
    pub status: String,
    /// When the transition the current status is waiting out falls due, and `None` for a
    /// connection that is not waiting on one.
    pub settles_at: Option<Instant>,
    pub tags: HashMap<String, String>,
}

impl PrivateConnectionRecord {
    /// The modelled `PrivateConnectionSummary` for this record: the ONE place a stored
    /// connection's reported values are rendered, which the create's and the read's own answers
    /// are built from, so the three cannot disagree about what one connection looks like.
    ///
    /// `resourceGatewayId` is reported for no connection: it is the ARN of a VPC Lattice
    /// Resource Gateway, and nothing here creates one, so there is no gateway to name.
    /// `certificateExpiryTime` is reported for none either — it is "only present when a
    /// certificate is associated", and nothing here reads inside the certificate a create
    /// supplied.
    #[must_use]
    pub fn to_summary(&self) -> PrivateConnectionSummary {
        PrivateConnectionSummary {
            name: self.name.clone(),
            r#type: self.connection_type.clone(),
            resource_gateway_id: None,
            host_address: self.host_address.clone(),
            vpc_id: self.vpc_id.clone(),
            resource_configuration_id: self.resource_configuration_id.clone(),
            status: self.status.clone(),
            certificate_expiry_time: None,
            dns_resolution: self.dns_resolution.clone(),
            failure_message: None,
        }
    }

    /// What `CreatePrivateConnection` answers for this record: its reported values
    /// ([`Self::to_summary`]) beside the tag set it carries.
    #[must_use]
    pub fn to_create_output(&self) -> CreatePrivateConnectionOutput {
        let reported = self.to_summary();
        CreatePrivateConnectionOutput {
            name: reported.name,
            r#type: reported.r#type,
            resource_gateway_id: reported.resource_gateway_id,
            host_address: reported.host_address,
            vpc_id: reported.vpc_id,
            resource_configuration_id: reported.resource_configuration_id,
            status: reported.status,
            certificate_expiry_time: reported.certificate_expiry_time,
            dns_resolution: reported.dns_resolution,
            failure_message: reported.failure_message,
            tags: self.tags_to_api(),
        }
    }

    /// What `DescribePrivateConnection` answers for this record; see [`Self::to_create_output`].
    #[must_use]
    pub fn to_describe_output(&self) -> DescribePrivateConnectionOutput {
        let reported = self.to_summary();
        DescribePrivateConnectionOutput {
            name: reported.name,
            r#type: reported.r#type,
            resource_gateway_id: reported.resource_gateway_id,
            host_address: reported.host_address,
            vpc_id: reported.vpc_id,
            resource_configuration_id: reported.resource_configuration_id,
            status: reported.status,
            certificate_expiry_time: reported.certificate_expiry_time,
            dns_resolution: reported.dns_resolution,
            failure_message: reported.failure_message,
            tags: self.tags_to_api(),
        }
    }

    /// The stored tags, omitted entirely when the connection carries none.
    #[must_use]
    pub fn tags_to_api(&self) -> Option<HashMap<String, String>> {
        (!self.tags.is_empty()).then(|| self.tags.clone())
    }

    /// Whether `requested` asks for the connection this record already is.
    ///
    /// `CreatePrivateConnection` is `@idempotent` and carries no idempotency token, so what
    /// tells a RETRY of a create from a second, different create of the same name is the
    /// configuration itself: every member the mode and the tag set state, and nothing this
    /// service decided about the connection afterwards.
    #[must_use]
    pub fn same_configuration(&self, requested: &Self) -> bool {
        self.connection_type == requested.connection_type
            && self.host_address == requested.host_address
            && self.vpc_id == requested.vpc_id
            && self.subnet_ids == requested.subnet_ids
            && self.security_group_ids == requested.security_group_ids
            && self.ip_address_type == requested.ip_address_type
            && self.ipv4_addresses_per_eni == requested.ipv4_addresses_per_eni
            && self.port_ranges == requested.port_ranges
            && self.resource_configuration_id == requested.resource_configuration_id
            && self.certificate == requested.certificate
            && self.dns_resolution == requested.dns_resolution
            && self.tags == requested.tags
    }
}

impl ComAmazonawsDevopsagentDevopsagentState {
    /// Materialise every Private Connection transition the clock has already made due at `now`:
    /// a creation that has settled reaches [`PRIVATE_CONNECTION_STATUS_ACTIVE`], and a deletion
    /// that has settled takes the connection away.
    ///
    /// Called by every operation of this plane BEFORE it reads or writes anything, so what a
    /// caller sees is the state the clock owed at the instant it asked — a transition that was
    /// owed at that instant even if nobody had called.
    pub fn settle_private_connections(&mut self, now: Instant) {
        self.private_connections.retain(|_, connection| {
            let due = connection.settles_at.is_some_and(|settles_at| now >= settles_at);
            if !due {
                return true;
            }
            if connection.status == PRIVATE_CONNECTION_STATUS_DELETE_IN_PROGRESS {
                return false;
            }
            connection.status = PRIVATE_CONNECTION_STATUS_ACTIVE.to_string();
            connection.settles_at = None;
            true
        });
    }

    /// The stored Private Connections in a stable order: by name, which is the identity each is
    /// addressed by, so a listing reports them in one order no later create or delete
    /// reshuffles.
    #[must_use]
    pub fn private_connections_ordered(&self) -> Vec<&PrivateConnectionRecord> {
        self.private_connections.values().collect()
    }
}
