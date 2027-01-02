// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-context-context service.
//!
//! One store holds the two resources of the connection -> agent-context lifecycle,
//! plus the bookkeeping the modelled contract needs: a monotonic sequence so a
//! listing pages deterministically even after a delete, and the idempotency-token
//! maps the `@idempotencyToken` creates replay through.
//!
//! The derivation helpers (ids, ARNs, timestamps, the opaque page token, the
//! reported projection of a stored record) live here rather than in one
//! operation's file because several operations read them, and because each is a
//! property of the STORE rather than of a single request.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    AccessConfig, AgentContextSummary, ConflictException, ConnectionFailure, ConnectionMapping,
    ConnectionSummary, DataSourceReference, DataSourceScope, EncryptionConfig,
    EntityResolutionConfig,
    GlueConnectionMapping, IngestionConfig, ResourceNotFoundException,
    ServiceQuotaExceededException, SyncSchedule, TraceAnalysisConfig, TrustedIdentitySource,
    ValidationException, ValidationExceptionField, WorkforceSignInConfig,
};

/// The curation-policy resource: its stored record, its published versions and the
/// derivations every read of one projects.
mod curation_policies;

pub use curation_policies::*;

/// The change-set resource: the record a write to an agent context is applied
/// through, and the lifecycle its status walks.
mod change_sets;

pub use change_sets::*;

/// The items a change set carries: the entity one operation names, and the rules
/// every item of a write has to satisfy.
mod change_set_operations;

pub use change_set_operations::*;

/// The task resource: the asynchronous import an agent context runs, the change sets
/// it creates, and the derivations every read of one projects.
mod tasks;

pub use tasks::*;

/// The SQL data plane: the AWS Glue tables a query reads, the rows they hold, and the
/// typed answer the in-process SQL engine computes over them.
mod sql_queries;

pub use sql_queries::*;

/// The ingestion scope a connection carries: which resources of its data source a
/// selector names, and whether that data source really holds them.
mod connection_scope;

pub use connection_scope::*;

/// The data-source ingestion of a connected AWS Glue Data Catalog: what a catalog sync
/// projects into an agent context's graph, and when that projection falls due.
mod catalog_ingestion;

pub use catalog_ingestion::*;

/// The resource-based policy an agent context carries, and the conditional-write rule
/// every operation on one shares.
mod resource_policies;

pub use resource_policies::*;

/// The agentic retrieval an agent context answers a question with: the entities its
/// applied change sets left in its graph, which of them the question names, and the
/// answer composed from those.
mod agentic_retrieval;

pub use agentic_retrieval::*;

/// The HTTP status every successful call of this service answers with.
///
/// This service speaks ONE protocol — `smithy_query(query="service_info")` reports
/// `protocols: [rpcv2Cbor]` — and that is an RPC protocol: a call names its operation
/// in the request (`POST /service/Context/operation/<Operation>`) and both documents
/// travel in the body, so the `@http` trait's method, URI and `code:` describe a REST
/// interface this wire never offers and bind nothing. A successful RPC call is
/// therefore HTTP 200 carrying the operation's output shape, including an output shape
/// with no members, which encodes as an empty CBOR map rather than as an absent body.
/// Any other 2xx would promise a client something the protocol does not define — a 204
/// is specified to carry no body at all — so no operation of this service takes its
/// modelled `@http` code as its wire status, whatever that code says.
pub const WIRE_SUCCESS_STATUS: u16 = 200;

/// The region a resource is recorded in when the request carries no SigV4
/// credential scope to read one from (an unsigned, in-process call).
pub const DEFAULT_REGION: &str = "us-east-1";

/// This service's ARN service segment: every `*ArnString` pattern in the model is
/// `^arn:(aws|aws-cn|aws-us-gov):context:…`.
pub const ARN_SERVICE: &str = "context";

/// The ARN resource type an agent context is published under —
/// `AgentContextArnString`'s pattern is `…:agent-context/<id>`.
pub const AGENT_CONTEXT_ARN_RESOURCE: &str = "agent-context";

/// The ARN resource type a connection is published under —
/// `ConnectionArnString`'s pattern is `…:connection/<id>`.
pub const CONNECTION_ARN_RESOURCE: &str = "connection";

/// `AgentContextStatus`/`ConnectionStatus`: "ready to use".
pub const STATUS_ACTIVE: &str = "ACTIVE";

/// `AgentContextStatus`/`ConnectionStatus`: "being created".
pub const STATUS_CREATING: &str = "CREATING";

/// `AgentContextStatus`: "being updated".
pub const STATUS_UPDATING: &str = "UPDATING";

/// `ConnectionStatus`: "The connection is being deleted."
pub const STATUS_DELETING: &str = "DELETING";

/// `ResourceSubStatus`: "AWS Glue validated the AWS Glue connection … A connection
/// created with `publish` set to `false` waits here."
pub const SUB_STATUS_GLUE_CONNECTION_VALIDATED: &str = "GLUE_CONNECTION_VALIDATED";

/// `ResourceSubStatus`: the sync job of a third-party connection has been created —
/// the milestone an `UpdateConnection` that publishes the connection reaches, while
/// AWS Glue finishes provisioning the managed crawler behind it.
pub const SUB_STATUS_SYNC_JOB_CREATED: &str = "SYNC_JOB_CREATED";

/// `EncryptionMode`: "Encrypted with an AWS owned key" — the mode of an agent
/// context created through an API that takes no encryption settings.
pub const ENCRYPTION_MODE_AWS_OWNED: &str = "AWS_OWNED";

/// The value `WorkforceSignInStatus`, `TraceAnalysisStatus`,
/// `EntityResolutionStatus` and `ContextAgentTracesStatus` all spell "on".
pub const STATUS_ENABLED: &str = "ENABLED";

/// The value those same enums spell "off".
pub const STATUS_DISABLED: &str = "DISABLED";

/// `ResourceType`'s value for an agent context, for the `resourceType` an error
/// about one carries.
pub const RESOURCE_TYPE_AGENT_CONTEXT: &str = "agent-context";

/// `ResourceType`'s value for a connection.
pub const RESOURCE_TYPE_CONNECTION: &str = "connection";

/// `ResourceType`'s value for a curation policy.
pub const RESOURCE_TYPE_CURATION_POLICY: &str = "curation-policy";

/// `ValidationExceptionReason`'s value for "One or more fields failed validation.
/// `fieldList` describes them."
pub const VALIDATION_REASON_FIELD: &str = "fieldValidationFailed";

/// `ConnectionType`'s value for an AWS Glue Data Catalog.
pub const CONNECTION_TYPE_GLUE_DATA_CATALOG: &str = "GLUE_DATA_CATALOG";

/// `ConnectionType`'s value for an Amazon Bedrock knowledge base.
pub const CONNECTION_TYPE_BEDROCK_KNOWLEDGE_BASE: &str = "BEDROCK_KNOWLEDGE_BASE";

/// `ConnectionType`'s value for a Databricks third-party catalog.
pub const CONNECTION_TYPE_DATABRICKS: &str = "DATABRICKS";

/// `ConnectionType`'s value for a Snowflake third-party catalog.
pub const CONNECTION_TYPE_SNOWFLAKE: &str = "SNOWFLAKE";

/// The `SyncFrequency` a third-party connection re-syncs at when the request names
/// no schedule: `syncSchedule`'s doc on CreateConnection — "If you omit it, the
/// default is DAILY."
pub const DEFAULT_SYNC_FREQUENCY: &str = "DAILY";

/// The `SyncFrequency` values catalog synchronization actually runs, from
/// `SyncSchedule.frequency`'s doc: HOURLY "Every 60 minutes", DAILY "Every 1,440
/// minutes", while WEEKLY and MONTHLY are "Not supported. You can save this value
/// on a connection created with `publish` set to `false`, but publishing the
/// connection with this value returns `ValidationException`."
pub const PUBLISHABLE_SYNC_FREQUENCIES: &[&str] = &["HOURLY", "DAILY"];

/// The conditions `acknowledgements` accepts, from its own doc: "Specify
/// CUSTOMER_MANAGED_KEY when the knowledge base is encrypted with an AWS KMS
/// customer managed key … An unknown or repeated value also fails with
/// ValidationException."
pub const ACKNOWLEDGEMENT_VALUES: &[&str] = &["CUSTOMER_MANAGED_KEY"];

/// The prefix of an `AgentContextId`, as the model's own examples write one
/// (`ac-4f2a9c1e7b3d4a6f8e0c2b5d7a9f1e3c`).
pub const AGENT_CONTEXT_ID_PREFIX: &str = "ac-";

/// The prefix of a `ConnectionId`: `ConnectionMapping.connectionId`'s doc says a
/// connection is addressed "by its ID (which starts with `conn-`)".
pub const CONNECTION_ID_PREFIX: &str = "conn-";

/// The name an agent context created without one carries — `name`'s doc: "If you
/// omit it, the name is default."
pub const DEFAULT_AGENT_CONTEXT_NAME: &str = "default";

/// How long after the call that starts it a pending agent-context status settles.
///
/// `CreateAgentContext`'s doc is "Creation is asynchronous. GetAgentContext returns
/// its status", so a created agent context is CREATING before it is ACTIVE. The
/// span is the emulator's own choice — the model documents no duration — and it is
/// recorded as a due INSTANT on the record rather than waited for, so no request
/// ever blocks on it.
pub const STATUS_SETTLE_AFTER: Duration = Duration::from_secs(3);

/// How many user tags a resource carries before a create refuses with the modelled
/// `ServiceQuotaExceededException`.
///
/// From `tags`' own doc on CreateAgentContext and CreateConnection: "up to 200 in
/// the request, of which at most 50 can be user tags … If you specify more than 50
/// user tags, the request fails with ServiceQuotaExceededException".
pub const MAX_USER_TAGS: usize = 50;

/// The tag-key prefix that makes a tag an AWS tag rather than a user tag — "Keys
/// can't start with aws:" in the same doc.
pub const AWS_TAG_KEY_PREFIX: &str = "aws:";

/// The `quotaCode` a tag-count refusal names, so a caller can look the quota up.
pub const USER_TAGS_QUOTA_CODE: &str = "TagsPerResource";

/// The `serviceCode` every quota of this service is published under: its SigV4
/// signing name (`smithy_query(query="service_info")`).
pub const SERVICE_CODE: &str = "context";

/// How many agent contexts this store holds before `CreateAgentContext` refuses.
///
/// The emulator's OWN ceiling rather than a claim about any account's quota: it is
/// what stops a caller looping on create from growing the store until the process
/// runs out of memory, and it is set far above any workflow an emulator serves.
pub const MAX_AGENT_CONTEXTS: usize = 10_000;

/// How many connections this store holds before `CreateConnection` refuses, for the
/// same reason as [`MAX_AGENT_CONTEXTS`].
pub const MAX_CONNECTIONS: usize = 10_000;

/// How many client tokens one store remembers. An evicted token is
/// indistinguishable from one whose idempotency window has passed: the next request
/// carrying it is served as a fresh one.
pub const MAX_REMEMBERED_CLIENT_TOKENS: usize = 4_096;

/// The page size a listing uses when the request names no `maxResults`.
///
/// `ListAgentContexts`' `maxResults` doc: "Maximum number of results per page
/// (upper bound, not a target). Defaults to 50 when absent."
pub const DEFAULT_MAX_RESULTS: i32 = 50;

/// The ceiling `maxResults` is clamped to: its own `@range(min: 1, max: 100)`.
pub const MAX_RESULTS_CEILING: i32 = 100;

/// A stored connection: everything `CreateConnection` persisted and `GetConnection`
/// reports back.
#[derive(Debug, Clone)]
pub struct StoredConnection {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub data_source: DataSourceReference,
    pub scope: Option<DataSourceScope>,
    pub access_config: Option<AccessConfig>,
    pub sync_schedule: Option<SyncSchedule>,
    pub ingestion_config: IngestionConfig,
    pub glue_connection_mappings: Vec<GlueConnectionMapping>,
    pub status: String,
    pub sub_status: Option<String>,
    /// When a pending status (CREATING while synchronization is being provisioned,
    /// UPDATING while a change is being applied) becomes ACTIVE, or `None` while the
    /// connection owes no transition. Recorded rather than slept on; a read
    /// materialises the transition the clock has already made due.
    pub settles_at: Option<SystemTime>,
    pub failure: Option<ConnectionFailure>,
    pub acknowledgements: Vec<String>,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When a DELETING connection's record is due to disappear, or `None` while the
    /// connection is not being deleted. Recorded as an instant rather than waited
    /// for, so no request ever blocks on the cleanup.
    pub deletion_due: Option<SystemTime>,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredConnection {
    /// Materialise the status transition the clock has made due, if any.
    ///
    /// The connection was owed ACTIVE at [`settles_at`](Self::settles_at) whether or
    /// not anybody called, so reporting it is not a change the caller caused. The
    /// milestone goes with it: `subStatus` is "Absent in every other status" than
    /// CREATING and DELETING.
    pub fn settle(&mut self, now: SystemTime) {
        if self.settles_at.is_some_and(|due| now >= due) {
            self.status = STATUS_ACTIVE.to_string();
            self.sub_status = None;
            self.settles_at = None;
        }
    }

    /// Start a pending status that settles to ACTIVE one span from `now`.
    pub fn begin(&mut self, status: &str, now: SystemTime) {
        self.status = status.to_string();
        self.settles_at = Some(now + STATUS_SETTLE_AFTER);
    }

    /// The connection's `glueConnectionMappings` as the wire reports them: "Absent
    /// when none is configured."
    pub fn reported_glue_connection_mappings(&self) -> Option<Vec<GlueConnectionMapping>> {
        (!self.glue_connection_mappings.is_empty()).then(|| self.glue_connection_mappings.clone())
    }

    /// Whether the connection is being deleted — the state `ConnectionStatus`
    /// spells DELETING, which a caller may read before the cleanup finishes.
    pub fn is_deleting(&self) -> bool {
        self.deletion_due.is_some()
    }

    /// Start the asynchronous deletion: the connection reads DELETING and its record
    /// is due to disappear one span from `now`.
    ///
    /// `ResourceSubStatus`' doc — "A DELETING connection keeps the milestone it had
    /// reached. Deletion has no milestones of its own" — so `subStatus` is left as
    /// it was.
    pub fn begin_deletion(&mut self, now: SystemTime) {
        self.status = STATUS_DELETING.to_string();
        self.deletion_due = Some(now + STATUS_SETTLE_AFTER);
        self.updated_at = write_instant(now, self.updated_at);
        // Nothing else is owed on a record that is being removed: the transition a
        // pending status was waiting for will never be reported.
        self.settles_at = None;
    }

    /// The condensed projection `ListConnections` reports.
    ///
    /// Every member is read from the one stored record every full read of the
    /// connection projects: `type` is "The kind of external data source", which the
    /// stored `dataSource.type` is the authoritative copy of, and `dataSource` and
    /// `scope` are reported "in the same form as the … that GetConnection returns".
    pub fn summary(&self) -> ConnectionSummary {
        ConnectionSummary {
            id: self.id.clone(),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            r#type: Some(self.data_source.r#type.clone()),
            status: Some(self.status.clone()),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            data_source: Some(self.data_source.clone()),
            scope: self.scope.clone(),
        }
    }
}

/// A stored agent context: everything the create persisted, which every read of the
/// resource projects.
#[derive(Debug, Clone)]
pub struct StoredAgentContext {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    /// When a pending status (CREATING, UPDATING) becomes ACTIVE, or `None` once it
    /// has. Recorded rather than slept on; a read materialises the transition the
    /// clock has already made due.
    pub settles_at: Option<SystemTime>,
    /// When the agent context last REACHED [`STATUS_ACTIVE`], or `None` while it has
    /// never been active. The instant the clock owed the transition, not the instant a
    /// read materialised it, so what is derived from it is the same for every reader.
    pub active_since: Option<SystemTime>,
    pub connection_mappings: Vec<ConnectionMapping>,
    /// The watermark of the source each connected data source's last published ingestion
    /// projected, keyed by the ARN of the connection that produced it: a value the next
    /// pass compares the source against WITHOUT building its projection, so a sync is
    /// published again exactly when the source's scoped metadata has moved.
    pub ingested_watermarks: BTreeMap<String, String>,
    pub encryption_config: EncryptionConfig,
    pub trace_analysis_config: TraceAnalysisConfig,
    pub workforce_sign_in_config: WorkforceSignInConfig,
    pub entity_resolution_config: EntityResolutionConfig,
    pub trusted_identity_sources: Vec<TrustedIdentitySource>,
    /// The opaque id assigned to the stored `signInUrl`, which `mcpServerUrl`
    /// carries as its `tenantId`. Minted when a sign-in URL is stored and dropped
    /// with it.
    pub sign_in_tenant_id: Option<String>,
    pub curation_policy_ids: Vec<String>,
    /// The resource-based policy attached to this agent context, or `None` while it
    /// has none. Part of the record because "Only agent contexts support
    /// resource-based policies", so the policy is reached through the agent context's
    /// ARN and is gone once the agent context is.
    pub resource_policy: Option<StoredResourcePolicy>,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredAgentContext {
    /// Materialise the status transition the clock has made due, if any.
    ///
    /// This is the ONE write a read of the resource may perform: the agent context
    /// was owed ACTIVE at [`settles_at`](Self::settles_at) whether or not anybody
    /// called, so reporting it is not a change the caller caused.
    pub fn settle(&mut self, now: SystemTime) {
        let Some(due) = self.settles_at.filter(|due| now >= *due) else {
            return;
        };
        self.status = STATUS_ACTIVE.to_string();
        self.settles_at = None;
        // The instant the status was OWED, so everything a later transition is timed
        // from — a connected source's first sync, for one — is timed from the clock
        // rather than from whenever a reader came along.
        self.active_since = Some(due);
    }

    /// Start a pending status that settles to ACTIVE one span from `now`.
    pub fn begin(&mut self, status: &str, now: SystemTime) {
        self.status = status.to_string();
        self.settles_at = Some(now + STATUS_SETTLE_AFTER);
    }

    /// Whether the agent context reads ACTIVE at the instant `at`: the stored status,
    /// or a pending one whose transition the clock had already made due by then.
    ///
    /// A question rather than a materialisation, so asking it about a PAST instant —
    /// which is what a transition that fell due before this request does — leaves the
    /// record for its own reader to settle.
    pub fn is_active_at(&self, at: SystemTime) -> bool {
        self.status == STATUS_ACTIVE || self.settles_at.is_some_and(|due| at >= due)
    }

    /// Whether workforce sign-in reads ENABLED: `WorkforceSignInConfig.status`
    /// "Reads ENABLED while a `signInUrl` is stored, DISABLED otherwise."
    pub fn workforce_sign_in_enabled(&self) -> bool {
        self.workforce_sign_in_config
            .sign_in_url
            .as_ref()
            .is_some_and(|url| !url.is_empty())
    }

    /// The workforce sign-in settings as the wire reports them: the stored URL, with
    /// `status` derived from whether one is stored.
    pub fn reported_workforce_sign_in_config(&self) -> WorkforceSignInConfig {
        WorkforceSignInConfig {
            status: Some(
                if self.workforce_sign_in_enabled() {
                    STATUS_ENABLED
                } else {
                    STATUS_DISABLED
                }
                .to_string(),
            ),
            sign_in_url: self.workforce_sign_in_config.sign_in_url.clone(),
        }
    }

    /// The MCP server URL, which `McpServerUrl` documents as "the agent context's
    /// MCP endpoint with two query parameters: `login_hint`, which is the
    /// percent-encoded `signInUrl`, and `tenantId`, an opaque ID that AWS Context
    /// assigns to that sign-in URL" — and "Absent while workforce sign-in is
    /// DISABLED".
    ///
    /// `endpoint` is this emulator's own base URL (`ctx.endpoint()`), so the address
    /// leads back here rather than to the real service.
    pub fn mcp_server_url(&self, endpoint: &str) -> Option<String> {
        let sign_in_url = self.workforce_sign_in_config.sign_in_url.as_ref()?;
        if sign_in_url.is_empty() {
            return None;
        }
        let tenant_id = self.sign_in_tenant_id.as_ref()?;
        let login_hint = ::percent_encoding::utf8_percent_encode(
            sign_in_url,
            ::percent_encoding::NON_ALPHANUMERIC,
        );
        Some(format!(
            "{endpoint}/api/v1/agent-contexts/{id}/mcp?login_hint={login_hint}&tenantId={tenant_id}",
            id = self.id
        ))
    }

    /// The agent context's `connectionMappings` as the wire reports them.
    pub fn reported_connection_mappings(&self) -> Option<Vec<ConnectionMapping>> {
        Some(self.connection_mappings.clone())
    }

    /// The trusted identity sources as the wire reports them —
    /// "Absent or empty: only the owner's account is trusted", so an empty stored
    /// list is reported absent.
    pub fn reported_trusted_identity_sources(&self) -> Option<Vec<TrustedIdentitySource>> {
        (!self.trusted_identity_sources.is_empty())
            .then(|| self.trusted_identity_sources.clone())
    }

    /// The condensed projection `ListAgentContexts` reports.
    pub fn summary(&self) -> AgentContextSummary {
        AgentContextSummary {
            id: self.id.clone(),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            status: Some(self.status.clone()),
            created_at: Some(timestamp(self.created_at)),
            updated_at: timestamp(self.updated_at),
            workforce_sign_in_config: Some(self.reported_workforce_sign_in_config()),
        }
    }
}

/// Per-service state for com-amazonaws-context-context. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsContextContextState {
    /// Every connection this account holds, by `connectionId`.
    pub connections: HashMap<String, StoredConnection>,
    /// Every agent context this account holds, by `agentContextId`.
    pub agent_contexts: HashMap<String, StoredAgentContext>,
    /// Every curation policy this account holds, by `curationPolicyId`.
    pub curation_policies: HashMap<String, StoredCurationPolicy>,
    /// Every task this account holds, by `taskId`.
    pub tasks: HashMap<String, StoredTask>,
    /// Every change set this account holds, by `changeSetId`.
    pub change_sets: HashMap<String, StoredChangeSet>,
    /// What a `clientToken` already produced, keyed by `<operation>#<token>`.
    pub idempotency: HashMap<String, RememberedCreate>,
    /// The order those tokens were remembered in, so the oldest is evicted first.
    idempotency_order: VecDeque<String>,
    /// The next insertion-order position, handed out by [`Self::next_seq`].
    next_seq: u64,
    /// The secret this store's `nextToken`s are authenticated under, so a cursor a
    /// caller assembled names no position at all. Drawn from the system's randomness
    /// when the store is created, held only in memory and never reported.
    page_token_key: ::service_common::page_tokens::PageTokenKey,
}

/// What one `clientToken` produced: the resource it created, and the fingerprint of
/// the request that created it — so a retry with the SAME token and a DIFFERENT
/// request can be told apart from a true retry.
#[derive(Debug, Clone)]
pub struct RememberedCreate {
    pub resource_id: String,
    pub fingerprint: String,
}

/// Why a requested connection mapping cannot be stored.
///
/// Two of the modelled errors, which the calling operation lifts into its own error
/// channel: both `CreateAgentContext` and `UpdateAgentContext` declare them, so the
/// rule lives in one place and each handler only names its own enum.
#[derive(Debug)]
pub enum MappingRejection {
    /// The mapping names a connection this account does not hold (HTTP 404).
    NotFound(ResourceNotFoundException),
    /// The mapping names a connection that has not reached ACTIVE (HTTP 409).
    NotActive(ConflictException),
}

impl ComAmazonawsContextContextState {
    /// The next insertion-order position. Never reused, so a token minted for a page
    /// keeps resuming after the same record even once that record is deleted.
    pub fn next_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    /// Mint an `agentContextId` no stored agent context holds.
    pub fn mint_agent_context_id(&self) -> String {
        loop {
            let candidate = format!("{AGENT_CONTEXT_ID_PREFIX}{}", fresh_hex32());
            if !self.agent_contexts.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Mint a `connectionId` no stored connection holds.
    pub fn mint_connection_id(&self) -> String {
        loop {
            let candidate = format!("{CONNECTION_ID_PREFIX}{}", fresh_hex32());
            if !self.connections.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// What a previous call to `operation` carrying this `client_token` produced, if
    /// the record is still remembered and the resource it names still exists.
    pub fn replayed(
        &self,
        operation: &str,
        client_token: Option<&str>,
        exists: impl Fn(&Self, &str) -> bool,
    ) -> Option<RememberedCreate> {
        let remembered = self.idempotency.get(&token_key(operation, client_token?))?;
        exists(self, &remembered.resource_id).then(|| remembered.clone())
    }

    /// Record what a `clientToken` produced, evicting the oldest record once
    /// [`MAX_REMEMBERED_CLIENT_TOKENS`] are held.
    pub fn remember(
        &mut self,
        operation: &str,
        client_token: Option<&str>,
        resource_id: &str,
        fingerprint: String,
    ) {
        let Some(token) = client_token else {
            return;
        };
        let key = token_key(operation, token);
        let produced = RememberedCreate {
            resource_id: resource_id.to_string(),
            fingerprint,
        };
        if self.idempotency.insert(key.clone(), produced).is_none() {
            self.idempotency_order.push_back(key);
        }
        while self.idempotency_order.len() > MAX_REMEMBERED_CLIENT_TOKENS {
            if let Some(oldest) = self.idempotency_order.pop_front() {
                self.idempotency.remove(&oldest);
            }
        }
    }

    /// The stored connection a `ConnectionIdentifier` — a bare id or a full ARN —
    /// addresses.
    pub fn connection(&self, identifier: &str) -> Option<&StoredConnection> {
        self.connections.get(connection_id_of(identifier))
    }

    /// The same connection, mutably, for the write an update applies to it.
    pub fn connection_mut(&mut self, identifier: &str) -> Option<&mut StoredConnection> {
        self.connections.get_mut(connection_id_of(identifier))
    }

    /// Materialise every change to this store's connections the clock has already made
    /// due: the status each pending connection was owed, and the removal of each record
    /// whose cleanup has finished.
    ///
    /// Both were owed at the same instant whether or not anybody called, so making them
    /// on the way into a request reports the store's own state rather than a change the
    /// caller caused. Every path that reads a connection goes through this, so no two
    /// operations can disagree about which connections the store still holds or what
    /// status they read.
    pub fn advance_connections(&mut self, now: SystemTime) {
        for connection in self.connections.values_mut() {
            connection.settle(now);
        }
        self.purge_deleted_connections(now);
    }

    /// Drop every connection whose cleanup the clock has already made due.
    ///
    /// `DeleteConnection` leaves the connection DELETING and records when its record
    /// is due to disappear; that removal was owed at the same instant whether or not
    /// anybody called, so materialising it on the way into a request reports the
    /// store's own state rather than a change the caller caused. The idempotency
    /// records naming a removed connection go with it: they can never replay
    /// anything again, and nothing else would reclaim them.
    fn purge_deleted_connections(&mut self, now: SystemTime) {
        let due: Vec<String> = self
            .connections
            .values()
            .filter(|connection| connection.deletion_due.is_some_and(|due| now >= due))
            .map(|connection| connection.id.clone())
            .collect();
        for id in due {
            self.connections.remove(&id);
            self.forget_tokens_naming(&id);
        }
    }

    /// The ids of the agent contexts whose `connectionMappings` still name the
    /// connection `connection_id`, in ascending order so a refusal that reports them
    /// reads the same way whatever order the store holds them in.
    ///
    /// A mapping addresses its connection "by its ID (which starts with `conn-`) or
    /// its full ARN", so each stored mapping is compared by the id it names.
    pub fn agent_contexts_mapping_connection(&self, connection_id: &str) -> Vec<String> {
        let mut ids: Vec<String> = self
            .agent_contexts
            .values()
            .filter(|context| {
                context
                    .connection_mappings
                    .iter()
                    .any(|mapping| connection_id_of(&mapping.connection_id) == connection_id)
            })
            .map(|context| context.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// `requested` as the store holds it, or why it cannot be stored.
    ///
    /// `connectionMappings`' doc on both the create and the update: "Each … must
    /// exist, be owned by your account, and be ACTIVE", and `ConnectionMapping.type`
    /// is read-only — "AWS Context sets it from the referenced connection's data
    /// source type when you create or update the mapping." `connectionId` names its
    /// connection "by its ID (which starts with `conn-`) or its full ARN", and "AWS
    /// Context resolves an ID to an ARN in your account and the current Region", so the
    /// identifier is NORMALISED to that ARN here, on the one write path, rather than
    /// stored as sent. All three answers come from the stored connection, so an agent
    /// context can only map connections this account really holds, and one rule serves
    /// both operations.
    ///
    /// `region` is the request's, which is the Region a mapped id resolves against
    /// ([`referenced_connection_unavailable`]).
    pub fn resolved_connection_mappings(
        &self,
        requested: &[ConnectionMapping],
        region: &str,
    ) -> Result<Vec<ConnectionMapping>, MappingRejection> {
        let mut resolved = Vec::with_capacity(requested.len());
        for mapping in requested {
            let Some(connection) = self.connection(&mapping.connection_id) else {
                return Err(MappingRejection::NotFound(
                    referenced_connection_unavailable(region, &mapping.connection_id),
                ));
            };
            if connection.status != STATUS_ACTIVE {
                return Err(MappingRejection::NotActive(conflict(
                    RESOURCE_TYPE_CONNECTION,
                    &connection.id,
                    format!(
                        "Connection {} is {}. A connection must be ACTIVE before an agent \
                         context can map it.",
                        connection.id, connection.status
                    ),
                )));
            }
            resolved.push(ConnectionMapping {
                // "AWS Context resolves an ID to an ARN in your account and the current
                // Region", so what the store holds — and every read serves — is the
                // resolved reference: the ARN the mapped connection reports as its own,
                // whichever of the two forms the member accepts the caller sent.
                connection_id: connection.arn.clone(),
                r#type: Some(connection.data_source.r#type.clone()),
                ..mapping.clone()
            });
        }
        Ok(resolved)
    }

    /// One page of the agent-context listing: the summaries of at most `page_size`
    /// records that resume after `next_token`, and the `nextToken` that resumes where
    /// the page ended — `None` when nothing is left over. The whole answer is `None`
    /// when `next_token` is a value this store did not mint, which the caller refuses.
    ///
    /// Every record is settled against `now` first, so one walk both reports and
    /// materialises what the clock owes. `items`' doc orders the listing "most
    /// recently updated first"; the insertion sequence breaks a tie between two
    /// records that last changed in the same instant, which is what makes the order
    /// total and so a cursor over it sound.
    pub fn agent_context_page(
        &mut self,
        now: SystemTime,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<AgentContextSummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                AGENT_CONTEXT_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        // `PageTokenKey` is `Copy`, so the key is taken off the store before the walk
        // borrows the records it is about to report.
        let key = self.page_token_key;
        for context in self.agent_contexts.values_mut() {
            context.settle(now);
        }
        let (page, resume_at) = page_of(
            self.agent_contexts
                .values()
                .map(|record| (record_cursor(record.updated_at, record.seq), record)),
            resume_after,
            page_size,
        );
        Some((
            page.iter().map(|record| record.summary()).collect(),
            resume_at.map(|cursor| {
                encode_page_cursor(&key, AGENT_CONTEXT_PAGE_TOKEN_PREFIX, cursor)
            }),
        ))
    }

    /// One page of the connection listing, by the same rule as
    /// [`Self::agent_context_page`]: `ListConnections` reports "the connections in
    /// your account, most recently updated first".
    ///
    /// The only state this walk materialises is the cleanup the clock already made
    /// due, which is the same removal every read of a single connection reports — so
    /// a listing and a `GetConnection` can never disagree about what the account
    /// holds. A connection whose cleanup is still outstanding is reported, carrying
    /// the DELETING status it reads in.
    pub fn connection_page(
        &mut self,
        now: SystemTime,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<ConnectionSummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                CONNECTION_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        let key = self.page_token_key;
        self.advance_connections(now);
        let (page, resume_at) = page_of(
            self.connections
                .values()
                .map(|record| (record_cursor(record.updated_at, record.seq), record)),
            resume_after,
            page_size,
        );
        Some((
            page.iter().map(|record| record.summary()).collect(),
            resume_at
                .map(|cursor| encode_page_cursor(&key, CONNECTION_PAGE_TOKEN_PREFIX, cursor)),
        ))
    }

    /// The stored agent context an `AgentContextIdentifier` addresses, settled
    /// against `now`.
    pub fn settled_agent_context(
        &mut self,
        identifier: &str,
        now: SystemTime,
    ) -> Option<&mut StoredAgentContext> {
        let context = self
            .agent_contexts
            .get_mut(agent_context_id_of(identifier))?;
        context.settle(now);
        Some(context)
    }

    /// Drop the idempotency records naming a resource that no longer exists, so a
    /// token can never replay a create whose resource is gone.
    pub fn forget_tokens_naming(&mut self, resource_id: &str) {
        self.idempotency
            .retain(|_, remembered| remembered.resource_id != resource_id);
        self.idempotency_order
            .retain(|key| self.idempotency.contains_key(key));
    }

    /// Whether this account holds the curation policy `identifier` names.
    ///
    /// `curationPolicyIds`' doc on CreateAgentContext: "If a policy doesn't exist,
    /// the request fails with ResourceNotFoundException", so the question each
    /// caller asks is existence, which `CreateCurationPolicy` is what answers: a
    /// policy this store holds under the id the identifier names, whichever of the
    /// two forms the member accepts the request carried.
    pub fn holds_curation_policy(&self, identifier: &str) -> bool {
        self.curation_policy(identifier).is_some()
    }
}

/// The key a remembered client token is held under, so one token used on two
/// operations cannot replay across them.
fn token_key(operation: &str, client_token: &str) -> String {
    format!("{operation}#{client_token}")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsContextContextState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsContextContextState>)
}

/// The finest sub-second part an instant this service PUBLISHES carries: a thousandth of
/// a second.
///
/// The clock a handler reads is far finer than that, and the store keeps whatever it read
/// so two writes can be told apart; this is the resolution the reading is PUBLISHED at —
/// the one every instant of this API is quoted to, whichever member carries it.
const PUBLISHED_INSTANT: Duration = Duration::from_millis(1);

/// `at` as the whole number of [`PUBLISHED_INSTANT`]s since the epoch it falls in.
///
/// Every instant this service holds is a reading of the wall clock, or one derived from a
/// reading by a span of seconds, so it sits inside the window an `i64` of milliseconds
/// covers — roughly 292 million years either side of the epoch. The two ends are therefore
/// unreachable, and an instant outside the window is clamped to the nearest end rather than
/// wrapping to an instant somewhere else entirely.
fn published_millis(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// A stored instant as the modelled `Timestamp`: the instant the store holds, quoted at
/// the resolution this API publishes an instant at.
///
/// Every instant of this service — a resource's `createdAt` and `updatedAt`, the instant a
/// version was published at, a task's or a change set's own stamps — reaches the wire
/// through here, so the resolution is one property of the API rather than a choice each
/// projection makes. The sub-second part is KEPT rather than rounded down to the second the
/// instant fell in, because `updatedAt` is "when the resource last changed" and "equal to
/// createdAt until the first update": an instant quoted to the second alone would report
/// two changes a second apart as one, so a reader could not order them.
pub fn timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(published_millis(at))
}

/// The instant a write that happened at `at` stamps on a record whose reported instant
/// already stands at `held`.
///
/// The clock's own reading — except where that reading does not fall past the instant the
/// record already carries AS IT IS PUBLISHED. `updatedAt` is "when the resource last
/// changed", so a caller that writes a resource and reads it back has to see the write, and
/// two calls can land inside one published instant however the host is loaded. The later
/// write is then stamped at the next instant the published form can express, so what a read
/// reports is the ORDER of the writes rather than the resolution of the clock.
///
/// The reading itself is kept whole rather than truncated here, so the store orders two
/// records by the instants their writes really happened at, and only the publication of an
/// instant ([`timestamp`]) quotes it.
pub fn write_instant(at: SystemTime, held: SystemTime) -> SystemTime {
    at.max(published_instant(held) + PUBLISHED_INSTANT)
}

/// `at` as the instant [`timestamp`] publishes it as: the whole [`PUBLISHED_INSTANT`] it
/// falls in, which is what a later write has to be published PAST.
fn published_instant(at: SystemTime) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(u64::try_from(published_millis(at)).unwrap_or(0))
}

/// The region this request was signed for, defaulting to [`DEFAULT_REGION`].
///
/// An ARN region segment must match `[a-z0-9\-]{1,32}` (every `*ArnString` pattern
/// in this model says so), so a scope region outside that grammar is not stamped
/// into an ARN.
pub fn request_region(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= 32
                && region
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// `arn:aws:context:<region>:<account>:agent-context/<id>` —
/// `AgentContextArnString`'s pattern.
pub fn agent_context_arn(region: &str, agent_context_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{AGENT_CONTEXT_ARN_RESOURCE}/{agent_context_id}"),
    )
}

/// `arn:aws:context:<region>:<account>:connection/<id>` — `ConnectionArnString`'s
/// pattern.
pub fn connection_arn(region: &str, connection_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{CONNECTION_ARN_RESOURCE}/{connection_id}"),
    )
}

/// The `agentContextId` an `AgentContextIdentifier` names: the identifier itself, or
/// the id that follows the resource type when the caller sent the full ARN form the
/// member's pattern also accepts.
pub fn agent_context_id_of(identifier: &str) -> &str {
    resource_id_of(identifier, AGENT_CONTEXT_ARN_RESOURCE)
}

/// The `connectionId` a `ConnectionIdentifier` names, by the same rule.
pub fn connection_id_of(identifier: &str) -> &str {
    resource_id_of(identifier, CONNECTION_ARN_RESOURCE)
}

/// The id an identifier names, which is either a bare id of this service or the full
/// ARN form the member's pattern also accepts.
///
/// The ARN is read through the workspace's ONE parse of a caller-supplied resource
/// ARN (`service_common::arn`), so this service cannot disagree with any other about
/// what an ARN is: the value has to be a well-formed resource ARN whose VENDOR is
/// this service, whose ACCOUNT is this emulator's, and whose resource is of the
/// expected type. Anything else is handed back unchanged, which no stored id matches
/// — so the read that follows reports it as not found, naming what the caller sent.
fn resource_id_of<'a>(identifier: &'a str, resource: &str) -> &'a str {
    if !identifier.starts_with("arn:") {
        return identifier;
    }
    ::service_common::arn::parse_of(identifier, ARN_SERVICE)
        .filter(|arn| arn.account == ::engine::emulator_account_id())
        .and_then(|_| ::service_common::arn::resource_id_of_type(identifier, resource))
        .filter(|id| !id.is_empty())
        .unwrap_or(identifier)
}

/// 32 lowercase hexadecimal digits — the body of an id of this service, as the
/// model's own examples write one (`ac-4f2a9c1e7b3d4a6f8e0c2b5d7a9f1e3c`).
///
/// The bits are a fresh version-4 UUID's, reached through `emulator_telemetry`'s
/// uuid-backed id newtype, which this crate already depends on, so nothing here is
/// a hand-rolled generator.
fn fresh_hex32() -> String {
    ::emulator_telemetry::BatchId::random()
        .as_str()
        .chars()
        .filter(|c| *c != '-')
        .collect()
}

/// A fresh opaque id for a stored sign-in URL, which `mcpServerUrl` carries as its
/// `tenantId` ("an opaque ID that AWS Context assigns to that sign-in URL in your
/// account. Don't parse `tenantId`.").
pub fn mint_tenant_id() -> String {
    fresh_hex32()
}

/// The sequence an agent-context page cursor names, so a cursor minted for one
/// collection cannot be replayed against another.
const AGENT_CONTEXT_PAGE_TOKEN_PREFIX: &str = "agent-contexts:";

/// The sequence a connection page cursor names, for the same reason.
const CONNECTION_PAGE_TOKEN_PREFIX: &str = "connections:";

/// Where one record sits in the order a listing reports: when it last changed, and
/// its insertion sequence to break a tie.
pub type PageCursor = (u128, u64);

/// The cursor of one stored record: the instant its own listing orders by — the one
/// that listing's `items` doc names — and its insertion sequence.
///
/// The sequence breaks a tie between two records carrying the same instant, which is
/// what makes the order total and so a cursor over it sound.
pub fn record_cursor(at: SystemTime, seq: u64) -> PageCursor {
    (
        at
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        seq,
    )
}

/// One page of a listing over `entries`, each paired with its cursor: the records
/// that resume after `resume_after`, newest first, at most `page_size` of them, and
/// the cursor the NEXT page resumes after — `None` when nothing is left over.
///
/// Every listing of this service pages the same way, so the walk is written once
/// here and each collection only says which records and which cursor it offers.
/// "Resume where the previous page stopped" is "take the records that sort strictly
/// after the cursor", which keeps resuming correctly even when the record the token
/// named has since been deleted.
fn page_of<R>(
    entries: impl Iterator<Item = (PageCursor, R)>,
    resume_after: Option<PageCursor>,
    page_size: usize,
) -> (Vec<R>, Option<PageCursor>) {
    let mut remaining: Vec<(PageCursor, R)> = entries
        .filter(|(cursor, _)| resume_after.is_none_or(|resume| *cursor < resume))
        .collect();
    remaining.sort_by_key(|entry| ::std::cmp::Reverse(entry.0));
    let resume_at = (remaining.len() > page_size).then(|| remaining[page_size - 1].0);
    let page = remaining
        .into_iter()
        .take(page_size)
        .map(|(_, record)| record)
        .collect();
    (page, resume_at)
}

/// Mint the `nextToken` that resumes the listing of `prefix`'s collection after
/// `cursor`.
///
/// The token is the workspace's ONE authenticated continuation token
/// (`service_common::page_tokens`): the cursor travels inside it under an
/// HMAC-SHA256 authenticator computed with this store's own secret, so a caller
/// cannot assemble a cursor the listing never issued, and a token minted by another
/// store is refused for the same reason.
fn encode_page_cursor(
    key: &::service_common::page_tokens::PageTokenKey,
    prefix: &str,
    cursor: PageCursor,
) -> String {
    ::service_common::page_tokens::page_token(
        key,
        &format!("{prefix}{}:{}", cursor.0, cursor.1),
    )
}

/// Read a `nextToken` back, or `None` when it is not one this store minted for
/// `prefix`'s collection.
fn decode_page_cursor(
    key: &::service_common::page_tokens::PageTokenKey,
    prefix: &str,
    token: &str,
) -> Option<PageCursor> {
    let cursor = ::service_common::page_tokens::page_cursor(key, token)?;
    let (updated_at, seq) = cursor.strip_prefix(prefix)?.split_once(':')?;
    Some((updated_at.parse().ok()?, seq.parse().ok()?))
}

/// How many entries one page holds: the caller's `maxResults`, or the member's own
/// documented default when the caller names none, clamped into the modelled range.
///
/// The boundary walk already refuses a `maxResults` outside `@range(1..100)` before
/// a handler runs, so the clamp is defensive: a page size of zero would be a silent
/// dead end.
pub fn page_size(requested: Option<i32>) -> usize {
    page_size_with_default(requested, DEFAULT_MAX_RESULTS)
}

/// The same rule for a listing whose own `maxResults` documents a different default
/// from [`DEFAULT_MAX_RESULTS`]: the default belongs to the member, the clamp and the
/// conversion to a page size are the same for every listing of this service.
pub fn page_size_with_default(requested: Option<i32>, default: i32) -> usize {
    let size = requested.unwrap_or(default).clamp(1, MAX_RESULTS_CEILING);
    usize::try_from(size).unwrap_or(1)
}

/// A caller-supplied tag map as the store holds it: ordered by key, so two reads of
/// one resource report tags in the same order.
pub fn sorted_tags(tags: Option<HashMap<String, String>>) -> BTreeMap<String, String> {
    tags.unwrap_or_default().into_iter().collect()
}

/// How many of `tags` are USER tags — the ones the per-resource quota counts, which
/// `tags`' doc defines by excluding the reserved `aws:` key prefix.
pub fn user_tag_count(tags: &BTreeMap<String, String>) -> usize {
    tags.keys()
        .filter(|key| !key.starts_with(AWS_TAG_KEY_PREFIX))
        .count()
}

/// A description as the store holds it — `description`'s doc: "An empty string is
/// the same as none."
pub fn stored_description(description: Option<String>) -> Option<String> {
    description.filter(|text| !text.is_empty())
}

/// The agent context's encryption settings. The API takes no encryption member, so
/// a created agent context is encrypted with an AWS owned key, which
/// `EncryptionMode.AWS_OWNED` names and whose `keyArn` is "Absent for AWS_OWNED".
pub fn aws_owned_encryption() -> EncryptionConfig {
    EncryptionConfig {
        encryption_mode: ENCRYPTION_MODE_AWS_OWNED.to_string(),
        key_arn: None,
    }
}

/// The entity resolution settings a request's config is stored as.
///
/// `EntityResolutionConfig.status`: "A resource that has never set it reads
/// ENABLED", and `entityResolutionConfig`'s doc on CreateAgentContext: "When the
/// config or its status is absent, status reads ENABLED."
pub fn stored_entity_resolution_config(
    requested: Option<EntityResolutionConfig>,
) -> EntityResolutionConfig {
    EntityResolutionConfig {
        status: requested
            .and_then(|config| config.status)
            .filter(|status| !status.is_empty())
            .or_else(|| Some(STATUS_ENABLED.to_string())),
    }
}

/// The trace analysis settings a request's config is stored as.
///
/// `TraceAnalysisConfig.status`: "Defaults to ENABLED when you set
/// traceAnalysisConfig on CreateAgentContext … An agent context that has never set
/// it reads ENABLED when it has a traceAnalysisRole, and DISABLED otherwise", and
/// `includeContextAgentTraces`: "An agent context that has never set it reads
/// ENABLED."
pub fn stored_trace_analysis_config(
    requested: Option<TraceAnalysisConfig>,
) -> TraceAnalysisConfig {
    let requested = requested.unwrap_or_default();
    let role = requested
        .trace_analysis_role
        .filter(|role| !role.is_empty());
    let status = requested
        .status
        .filter(|status| !status.is_empty())
        .unwrap_or_else(|| {
            if role.is_some() {
                STATUS_ENABLED.to_string()
            } else {
                STATUS_DISABLED.to_string()
            }
        });
    TraceAnalysisConfig {
        status: Some(status),
        trace_analysis_role: role,
        include_context_agent_traces: Some(
            requested
                .include_context_agent_traces
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| STATUS_ENABLED.to_string()),
        ),
    }
}

/// The effective sync schedule of a connection of `connection_type`.
///
/// `syncSchedule`'s output doc: "Present for DATABRICKS and SNOWFLAKE connections
/// (DAILY if you didn't specify one). Absent for GLUE_DATA_CATALOG and
/// BEDROCK_KNOWLEDGE_BASE connections, which are event-driven."
pub fn effective_sync_schedule(
    connection_type: &str,
    requested: Option<SyncSchedule>,
) -> Option<SyncSchedule> {
    if !syncs_on_a_schedule(connection_type) {
        return None;
    }
    Some(requested.unwrap_or_else(|| {
        SyncSchedule::Frequency(DEFAULT_SYNC_FREQUENCY.to_string())
    }))
}

/// Whether a connection of this type re-syncs on a schedule at all: the two
/// event-driven types "have no sync job".
pub fn syncs_on_a_schedule(connection_type: &str) -> bool {
    !is_event_driven(connection_type)
}

/// Whether AWS Context holds connectivity resources of its own behind a connection of
/// this type, which deleting the connection has to remove.
///
/// `deletionMode`'s doc names them and draws the line: it "specifies what happens to
/// the connectivity resources behind the connection: the AWS Glue connection, whether
/// AWS Context created it or you specified an existing one", and "has no effect on
/// `GLUE_DATA_CATALOG` and `BEDROCK_KNOWLEDGE_BASE` connections" — the two event-driven
/// types front an AWS resource directly, so AWS Context provisioned nothing behind
/// them. `ResourceSubStatus` says the same from the other side: its milestones are the
/// "Create milestones of a `DATABRICKS` or `SNOWFLAKE` connection", the connections AWS
/// Context builds an AWS Glue connection and a sync job for.
pub fn fronts_connectivity_resources(connection_type: &str) -> bool {
    !is_event_driven(connection_type)
}

/// The two event-driven connection types, which bind to an AWS resource directly:
/// `GLUE_DATA_CATALOG` and `BEDROCK_KNOWLEDGE_BASE`.
pub fn is_event_driven(connection_type: &str) -> bool {
    connection_type == CONNECTION_TYPE_GLUE_DATA_CATALOG
        || connection_type == CONNECTION_TYPE_BEDROCK_KNOWLEDGE_BASE
}

/// The modelled 400 for a `syncSchedule` sent for a connection that has no sync job.
///
/// `syncSchedule`'s doc: it is "Not accepted for GLUE_DATA_CATALOG and
/// BEDROCK_KNOWLEDGE_BASE connections, which are event-driven" — the same refusal
/// whether the schedule arrives on the create or on an update, so it is worded once.
pub fn sync_schedule_on_an_event_driven_source(connection_type: &str) -> ValidationException {
    field_validation(
        "syncSchedule",
        format!(
            "A {connection_type} connection is event-driven and does not take a sync schedule."
        ),
    )
}

/// Why catalog synchronization cannot publish `schedule`, or `None` when it can.
///
/// From `SyncSchedule`'s own members: WEEKLY and MONTHLY are "Not supported … but
/// publishing the connection with this value returns ValidationException", and
/// `cronExpression` is "Not supported. Catalog synchronization doesn't support cron
/// schedules, so publishing a connection with this member returns
/// ValidationException."
pub fn unpublishable_sync_schedule(schedule: &SyncSchedule) -> Option<String> {
    match schedule {
        SyncSchedule::Frequency(frequency) => (!PUBLISHABLE_SYNC_FREQUENCIES
            .contains(&frequency.as_str()))
        .then(|| {
            format!(
                "Catalog synchronization does not support the {frequency} sync frequency. \
                 Specify one of {}.",
                PUBLISHABLE_SYNC_FREQUENCIES.join(", ")
            )
        }),
        SyncSchedule::cronExpression(_) => Some(
            "Catalog synchronization does not support cron schedules. Use \
             syncSchedule.frequency instead."
                .to_string(),
        ),
    }
}

/// Why a requested workforce sign-in config cannot be applied, or `None` when it
/// can.
///
/// `WorkforceSignInConfig.status`' doc: "ENABLED requires a `signInUrl`, supplied in
/// the same request or already stored on the resource", and `signInUrl`'s: "It
/// cannot be sent together with `status` DISABLED in the same request."
pub fn workforce_sign_in_rejection(
    requested: &WorkforceSignInConfig,
    stored_sign_in_url: Option<&str>,
) -> Option<String> {
    let requested_url = requested
        .sign_in_url
        .as_deref()
        .filter(|url| !url.is_empty());
    match requested.status.as_deref() {
        Some(STATUS_ENABLED) if requested_url.is_none() && stored_sign_in_url.is_none() => {
            Some("workforceSignInConfig.status ENABLED requires a signInUrl, in this request or already stored on the agent context.".to_string())
        }
        Some(STATUS_DISABLED) if requested_url.is_some() => Some(
            "workforceSignInConfig.signInUrl cannot be sent together with status DISABLED."
                .to_string(),
        ),
        _ => None,
    }
}

/// Why a requested trace analysis config cannot be applied, or `None` when it can.
///
/// `TraceAnalysisConfig.traceAnalysisRole`'s doc: "Required to set `status` to
/// `ENABLED`. You can't set it while `status` is `DISABLED`."
pub fn trace_analysis_rejection(
    requested: &TraceAnalysisConfig,
    stored_role: Option<&str>,
) -> Option<String> {
    let requested_role = requested
        .trace_analysis_role
        .as_deref()
        .filter(|role| !role.is_empty());
    match requested.status.as_deref() {
        Some(STATUS_ENABLED) if requested_role.is_none() && stored_role.is_none() => {
            Some("traceAnalysisConfig.status ENABLED requires a traceAnalysisRole, in this request or already stored on the agent context.".to_string())
        }
        Some(STATUS_DISABLED) if requested_role.is_some() => Some(
            "traceAnalysisConfig.traceAnalysisRole cannot be set while status is DISABLED."
                .to_string(),
        ),
        _ => None,
    }
}

/// The workforce sign-in settings after an update merges `requested` into `stored`.
///
/// `WorkforceSignInConfig`'s doc: "On `UpdateAgentContext`, AWS Context merges the
/// members that you send into the stored settings. Setting `status` to DISABLED
/// clears them", and `signInUrl`'s: "Sent alone, it replaces the stored URL and
/// turns sign-in ENABLED."
pub fn merged_workforce_sign_in_config(
    stored: &WorkforceSignInConfig,
    requested: WorkforceSignInConfig,
) -> WorkforceSignInConfig {
    if requested.status.as_deref() == Some(STATUS_DISABLED) {
        return WorkforceSignInConfig::default();
    }
    WorkforceSignInConfig {
        status: None,
        sign_in_url: requested
            .sign_in_url
            .filter(|url| !url.is_empty())
            .or_else(|| stored.sign_in_url.clone()),
    }
}

/// The trace analysis settings after an update merges `requested` into `stored`:
/// "an absent member leaves its stored value unchanged", while "Setting it to
/// DISABLED removes the role".
pub fn merged_trace_analysis_config(
    stored: &TraceAnalysisConfig,
    requested: TraceAnalysisConfig,
) -> TraceAnalysisConfig {
    let status = requested
        .status
        .filter(|status| !status.is_empty())
        .or_else(|| stored.status.clone());
    let role = if status.as_deref() == Some(STATUS_DISABLED) {
        None
    } else {
        requested
            .trace_analysis_role
            .filter(|role| !role.is_empty())
            .or_else(|| stored.trace_analysis_role.clone())
    };
    TraceAnalysisConfig {
        status,
        trace_analysis_role: role,
        include_context_agent_traces: requested
            .include_context_agent_traces
            .filter(|value| !value.is_empty())
            .or_else(|| stored.include_context_agent_traces.clone()),
    }
}

/// The entity resolution settings after an update merges `requested` into `stored`
/// ("Merged member-wise on Update").
pub fn merged_entity_resolution_config(
    stored: &EntityResolutionConfig,
    requested: EntityResolutionConfig,
) -> EntityResolutionConfig {
    EntityResolutionConfig {
        status: requested
            .status
            .filter(|status| !status.is_empty())
            .or_else(|| stored.status.clone()),
    }
}

/// A canonical rendering of a value a `clientToken` fingerprint covers.
///
/// The fingerprint decides whether a retry carrying a remembered token is the SAME
/// request, so it has to be stable for one request and differ for another. Each
/// member is rendered through `Debug`, which for these shapes walks only
/// structures, lists, options and strings — no map, so no iteration order to
/// disagree about. Tag maps reach it already ordered by key.
pub fn fingerprint_part(label: &str, value: &impl std::fmt::Debug) -> String {
    format!("{label}={value:?};")
}

/// The same rendering for a list whose ORDER is not significant, which the model
/// says of `trustedIdentitySources` ("Order is not significant … a list with the
/// stored entries in another order changes nothing").
pub fn unordered_fingerprint_part(label: &str, values: &[impl std::fmt::Debug]) -> String {
    let mut rendered: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
    rendered.sort();
    format!("{label}=[{}];", rendered.join(","))
}

/// The display noun an error uses for a resource of `resource_type`, so the message
/// reads as a sentence while `resourceType` carries the modelled enum value.
fn resource_noun(resource_type: &str) -> &'static str {
    match resource_type {
        RESOURCE_TYPE_CONNECTION => "Connection",
        RESOURCE_TYPE_CURATION_POLICY => "Curation policy",
        _ => "Agent context",
    }
}

/// The modelled 404 for a resource this account does not hold: the resource KIND it
/// addressed, then the identifier the caller sent, exactly as the request carried it
/// (a bare id, or the ARN form the member's pattern also accepts).
///
/// The sentence states the kind first and the reference after a colon, so the part a
/// caller reads back closes the message whatever resource kind the request addressed, and
/// no kind's sentence is worded differently from another's.
pub fn not_found(resource_type: &str, identifier: &str) -> ResourceNotFoundException {
    not_found_naming(resource_type, identifier, identifier)
}

/// The same 404 for an AGENT CONTEXT, which the sentence refers to by its ARN rather than
/// by the identifier the request carried.
///
/// An agent context is the one resource of this service whose refusals name it in the
/// `arn:…:agent-context/<id>` form, so a caller that sent the bare id still reads back the
/// fully qualified resource the request addressed — partition, region and account
/// included. The ARN is built from the id the identifier names
/// ([`agent_context_id_of`]), so a request that already sent the ARN form reads back the
/// same sentence.
pub fn agent_context_not_found(region: &str, identifier: &str) -> ResourceNotFoundException {
    let arn = agent_context_arn(region, agent_context_id_of(identifier));
    not_found_naming(RESOURCE_TYPE_AGENT_CONTEXT, identifier, &arn)
}

/// The one sentence behind both: the resource kind, then `named` — the reference the
/// kind's refusals carry — with `resource_id` reporting the identifier the request sent.
fn not_found_naming(
    resource_type: &str,
    identifier: &str,
    named: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("{} not found: {named}", resource_noun(resource_type)),
        resource_id: Some(identifier.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

/// The modelled 404 for a connection an agent context's `connectionMappings` REFERENCE
/// but this account cannot map.
///
/// `ConnectionMapping.connectionId`'s doc is "The connection, by its ID (which starts with
/// `conn-`) or its full ARN … AWS Context resolves an ID to an ARN in your account and the
/// current Region", so the reference the refusal reports — in the message and in
/// `resourceId` alike — is the ARN the mapping's identifier refers to: a caller reading it
/// back learns which account and Region the id was resolved against, which a bare id does
/// not say.
///
/// The sentence states both ways the reference can fail without choosing between them,
/// because `connectionMappings`' own requirement is that each entry "must exist, be owned
/// by your account, and be ACTIVE" and a store that holds no such connection cannot tell a
/// connection that was never created from one this account may not reach.
pub fn referenced_connection_unavailable(
    region: &str,
    identifier: &str,
) -> ResourceNotFoundException {
    let arn = connection_reference(region, identifier);
    ResourceNotFoundException {
        message: format!("Connection does not exist or is not accessible: {arn}"),
        resource_id: Some(arn),
        resource_type: Some(RESOURCE_TYPE_CONNECTION.to_string()),
    }
}

/// The ARN a `ConnectionIdentifier` refers to: the id resolved "to an ARN in your account
/// and the current Region", or the ARN itself when the member already carried one, which
/// is a reference of its own and names the account and Region it was written for.
fn connection_reference(region: &str, identifier: &str) -> String {
    if identifier.starts_with("arn:") {
        return identifier.to_string();
    }
    connection_arn(region, identifier)
}

/// The modelled 409 for a request the addressed resource's current state refuses.
pub fn conflict(
    resource_type: &str,
    resource_id: &str,
    message: String,
) -> ConflictException {
    ConflictException {
        message,
        resource_id: Some(resource_id.to_string()),
        resource_type: Some(resource_type.to_string()),
    }
}

/// The modelled 400 for one request member the service refuses, with the member
/// named in `fieldList` as `ValidationException.reason`'s `fieldValidationFailed`
/// requires ("One or more fields failed validation. `fieldList` describes them").
pub fn field_validation(field: &str, message: impl Into<String>) -> ValidationException {
    let message = message.into();
    ValidationException {
        message: message.clone(),
        reason: VALIDATION_REASON_FIELD.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: field.to_string(),
            message,
        }]),
    }
}

/// The modelled 400 for an idempotency token presented again with a request that is not
/// the one it was recorded for.
///
/// Every operation of this service that takes a `clientToken` documents the same contract
/// — a retry with an identical request replays the recorded answer, "a different request
/// returns `ValidationException`" — so the refusal is one sentence stating the rule, with
/// the member named and NOTHING of the caller's request in it: the token the caller sent
/// is a value this service refuses, not part of the sentence that refuses it.
///
/// `new_token_does` is the only part that varies: what a NEW token would let this
/// operation do (create a connection, start a task), which is the operation's own effect
/// rather than anything the request carries.
pub fn token_reused_with_other_request(new_token_does: &str) -> ValidationException {
    field_validation(
        "clientToken",
        format!(
            "Invalid value for `clientToken`: the clientToken was already used with a different \
             request. Reuse a token only to retry an identical request; send a new token to \
             {new_token_does}."
        ),
    )
}

/// The modelled 400 for a list member an operation requires entries in, which its own
/// `@length` admits empty: the member, the smallest count it accepts and the operation
/// that requires it, so a client reads back which input member to fill and with how much.
///
/// This is the wording the CONNECTION-MAPPING members of this service state the rule in.
/// A member whose refusal names what its list holds instead of a count takes
/// [`at_least_one`]: the service does not word every empty-list refusal the same way, so
/// the wording follows the member rather than one template covering them all.
pub fn minimum_entries(member: &str, minimum: usize, operation: &str) -> ValidationException {
    // One entry is an "entry"; a larger minimum is as many "entries".
    let noun = if minimum == 1 { "entry" } else { "entries" };
    field_validation(
        member,
        format!("{member} must contain at least {minimum} {noun} on {operation}."),
    )
}

/// The modelled 400 for a required list member an operation needs at least one entry in,
/// stated as what the list HOLDS: the member the request left empty, and the noun one of
/// its items is. Both come from the model — the member name from the request shape, the
/// noun from the items the member's own doc says it carries — and the refusal interpolates
/// nothing else, so it names the input to fill and what to fill it with and no more.
pub fn at_least_one(member: &str, item_noun: &str) -> ValidationException {
    field_validation(
        member,
        format!("{member} must hold at least one {item_noun}."),
    )
}

/// The modelled 400 for a numeric member whose DOCUMENTED range is narrower than the
/// `@range` its shape models, so the boundary walk admits a value the service does
/// not: the member, and the bounds every value it accepts lies between.
pub fn value_out_of_range(member: &str, minimum: i64, maximum: i64) -> ValidationException {
    field_validation(
        member,
        format!("{member} must be from {minimum} to {maximum}."),
    )
}

/// The modelled 402 for a request that would carry more user tags than one resource
/// may hold.
pub fn user_tag_quota_exceeded(requested: usize) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "The request specifies {requested} user tags, which exceeds the quota of \
             {MAX_USER_TAGS} user tags per resource."
        ),
        quota_code: Some(USER_TAGS_QUOTA_CODE.to_string()),
        service_code: Some(SERVICE_CODE.to_string()),
        resource_id: None,
        resource_type: None,
    }
}

/// The modelled 402 for a create that would grow a store past the ceiling this
/// emulator holds it at.
pub fn store_full(resource_type: &str, ceiling: usize) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "This account already holds the maximum of {ceiling} {resource_type} resources in \
             this Region."
        ),
        quota_code: Some(format!("{resource_type}-per-region")),
        service_code: Some(SERVICE_CODE.to_string()),
        resource_id: None,
        resource_type: Some(resource_type.to_string()),
    }
}

/// Project a stored connection into one of the output shapes that report the whole
/// resource.
///
/// `CreateConnection`, `GetConnection` and `UpdateConnection` each generate their OWN
/// output struct from the model, and the model gives all three the same fourteen members
/// — so the projection is written once here and instantiated with the shape the calling
/// operation answers in, rather than copied where the copies could drift.
#[macro_export]
macro_rules! connection_output {
    ($shape:ident, $record:expr) => {{
        let record: &$crate::state::StoredConnection = $record;
        $shape {
            id: record.id.clone(),
            arn: record.arn.clone(),
            name: record.name.clone(),
            data_source: record.data_source.clone(),
            scope: record.scope.clone(),
            access_config: record.access_config.clone(),
            sync_schedule: record.sync_schedule.clone(),
            ingestion_config: Some(record.ingestion_config.clone()),
            glue_connection_mappings: record.reported_glue_connection_mappings(),
            status: record.status.clone(),
            failure: record.failure.clone(),
            sub_status: record.sub_status.clone(),
            created_at: $crate::state::timestamp(record.created_at),
            updated_at: $crate::state::timestamp(record.updated_at),
        }
    }};
}

/// Project a stored agent context into one of the output shapes that report the
/// whole resource.
///
/// `CreateAgentContext`, `GetAgentContext` and `UpdateAgentContext` each generate
/// their OWN output struct from the model, and the model gives all three the same
/// fourteen members — so the projection is written once here and instantiated with
/// the shape the calling operation answers in, rather than copied three times where
/// the copies could drift.
#[macro_export]
macro_rules! agent_context_output {
    ($shape:ident, $record:expr, $endpoint:expr) => {{
        let record: &$crate::state::StoredAgentContext = $record;
        $shape {
            id: record.id.clone(),
            arn: record.arn.clone(),
            name: record.name.clone(),
            description: record.description.clone(),
            status: record.status.clone(),
            created_at: $crate::state::timestamp(record.created_at),
            updated_at: $crate::state::timestamp(record.updated_at),
            connection_mappings: record.reported_connection_mappings(),
            encryption_config: record.encryption_config.clone(),
            trace_analysis_config: Some(record.trace_analysis_config.clone()),
            workforce_sign_in_config: Some(record.reported_workforce_sign_in_config()),
            entity_resolution_config: Some(record.entity_resolution_config.clone()),
            mcp_server_url: record.mcp_server_url($endpoint),
            trusted_identity_sources: record.reported_trusted_identity_sources(),
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::{
        at_least_one, minimum_entries, referenced_connection_unavailable, VALIDATION_REASON_FIELD,
    };

    /// The clause the other empty-list rule states is a template over the MEMBER and the
    /// NOUN one entry of that list is — and nothing else: no count, and no operation name.
    /// The member is named in `fieldList` as well, where a client finds it without parsing
    /// prose.
    ///
    /// The rows are the member this service words the rule that way for,
    /// `CreateChangeSet.operations` ("The operations to write, each a
    /// `ChangeSetOperation`"), and a second member-and-noun pair, which is where the
    /// template's two variable parts are told apart.
    #[test]
    fn an_at_least_one_clause_names_the_member_and_what_its_list_holds() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "operations",
                "operation",
                "operations must hold at least one operation.",
            ),
            (
                "accessControlList",
                "entry",
                "accessControlList must hold at least one entry.",
            ),
        ];

        for (member, item_noun, expected) in rows {
            let case = format!("{member} holding at least one {item_noun}");
            let refusal = at_least_one(member, item_noun);
            assert_eq!(
                refusal.message, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason, VALIDATION_REASON_FIELD,
                "case {case:?}: expected the field-validation reason, got {:?}",
                refusal.reason
            );
            let named: Vec<String> = refusal
                .field_list
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            assert_eq!(
                named,
                vec![(*member).to_string()],
                "case {case:?}: expected fieldList to name the member, got {named:?}"
            );
        }
    }

    /// The clause a minimum-entry rule states is a template over the MEMBER, the minimum
    /// and the OPERATION, so a client reads which input member to fill from any of them —
    /// and the member is named in `fieldList` as well, where a client finds it without
    /// parsing prose.
    ///
    /// The rows are the connection-mapping members this model documents a minimum for:
    /// `CreateAgentContext.connectionMappings` ("CreateAgentContext requires at least one:
    /// an empty list returns ValidationException"), plus a two-entry minimum, which is
    /// where the count's noun agrees. A member whose refusal names what its list holds
    /// rather than a count is [`super::at_least_one`]'s, and is asserted beside it.
    #[test]
    fn a_minimum_entry_clause_names_the_member_the_count_and_the_operation() {
        let rows: &[(&str, usize, &str, &str)] = &[
            (
                "connectionMappings",
                1,
                "CreateAgentContext",
                "connectionMappings must contain at least 1 entry on CreateAgentContext.",
            ),
            (
                "connectionMappings",
                2,
                "UpdateAgentContext",
                "connectionMappings must contain at least 2 entries on UpdateAgentContext.",
            ),
        ];

        for (member, minimum, operation, expected) in rows {
            let case = format!("{member} at a minimum of {minimum} on {operation}");
            let refusal = minimum_entries(member, *minimum, operation);
            assert_eq!(
                refusal.message, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.reason, VALIDATION_REASON_FIELD,
                "case {case:?}: expected the field-validation reason, got {:?}",
                refusal.reason
            );
            let named: Vec<String> = refusal
                .field_list
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            assert_eq!(
                named,
                vec![(*member).to_string()],
                "case {case:?}: expected fieldList to name the member, got {named:?}"
            );
        }
    }

    /// A referenced connection's 404 reports ONE reference: the same value in the sentence
    /// and in `resourceId`, which is the id resolved against the request's account and
    /// Region, or the ARN the mapping already carried.
    #[test]
    fn a_referenced_connection_refusal_reports_one_reference() {
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a bare id",
                "us-west-2",
                "conn-1",
                "arn:aws:context:us-west-2:000000000000:connection/conn-1",
            ),
            (
                "a bare id in another Region",
                "eu-central-1",
                "conn-1",
                "arn:aws:context:eu-central-1:000000000000:connection/conn-1",
            ),
            (
                "an ARN the caller wrote",
                "us-west-2",
                "arn:aws:context:us-east-1:123456789012:connection/conn-2",
                "arn:aws:context:us-east-1:123456789012:connection/conn-2",
            ),
        ];

        for (case, region, identifier, reference) in rows {
            let refusal = referenced_connection_unavailable(region, identifier);
            let expected = format!("Connection does not exist or is not accessible: {reference}");
            assert_eq!(
                refusal.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.resource_id.as_deref(),
                Some(*reference),
                "case {case:?}: expected resourceId {reference:?}, got {:?}",
                refusal.resource_id
            );
        }
    }
}
