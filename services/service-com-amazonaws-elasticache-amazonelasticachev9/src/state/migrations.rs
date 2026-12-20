// SPDX-License-Identifier: CC0-1.0

use super::*;

/// `MigrationSummary$Status` while the migration's resources are set up and no
/// data is moving yet: what `PrepareMigration` ("prepares the serverless cache
/// for data migration by validating the configuration and setting up the
/// migration resources") leaves behind.
pub const MIGRATION_STATUS_PREPARED: &str = "prepared";

/// `MigrationSummary$Status` while data is being copied from the source: the
/// phase `StopMigration` is documented against ("stops an ongoing data sync
/// between the source and the serverless cache \u2026 valid only while the migration
/// is syncing").
pub const MIGRATION_STATUS_SYNCING: &str = "syncing";

/// `MigrationSummary$Status` after a `StopMigration`: "the migration remains
/// open and the data sync can be restarted".
pub const MIGRATION_STATUS_STOPPED: &str = "stopped";

/// `MigrationSummary$Status` while requests are being moved onto the target: the
/// phase `StopMigration` refuses in ("during cutover it returns
/// `InvalidServerlessCacheStateFault`").
pub const MIGRATION_STATUS_CUTOVER: &str = "cutover";

/// How ElastiCache refuses an operation on a serverless cache that carries no
/// open data migration, which is the condition
/// `ServerlessCacheNotUnderMigrationFault` is declared for.
///
/// The sentence AWS answers for that fault, which is not the sentence the model
/// DOCUMENTS the error shape with: a shape's documentation describes the
/// condition, and the message a refusal carries is the service's own text.
///
/// Wholly fixed text, with nothing of the request or the store in it, and stated
/// once so every operation of this service that answers that fault for a
/// serverless cache words it the same way.
pub const SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE: &str = "Serverless cache not under migration.";

/// How ElastiCache refuses an operation that would open a SECOND data migration
/// on a serverless cache that already carries one, which is the condition
/// `ServerlessCacheAlreadyUnderMigrationFault` is declared for ("a migration is
/// already in progress for this serverless cache").
///
/// The counterpart of [`SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE`] and worded the
/// same way: wholly fixed text, with nothing of the request or the store in it,
/// stated once so every operation of this service that answers that fault words
/// it the same way.
pub const SERVERLESS_ALREADY_UNDER_MIGRATION_MESSAGE: &str =
    "Serverless cache already under migration.";

/// The `NetworkType` a serverless cache has to be reached over to be the TARGET
/// of a data migration.
///
/// A migration opens a connection from the customer's own nodes into the cache,
/// and ElastiCache carries that out over IPv4 only, so a cache created on the
/// other network types the API offers (`smithy_query(query="shape",
/// shape="NetworkType")`: `ipv4 | ipv6 | dual_stack`) is no migration target at
/// all — which is what [`migration_target_network_refusal`] states.
pub const MIGRATION_TARGET_NETWORK_TYPE: &str = NETWORK_TYPE_IPV4;

/// How ElastiCache refuses a data migration into a serverless cache whose
/// `NetworkType` is not [`MIGRATION_TARGET_NETWORK_TYPE`], or `None` when the
/// cache is one a migration can read into.
///
/// Worded the way this service words the other precondition a migration target
/// either meets or does not ([`MIGRATION_NEEDS_AUTO_FAILOVER_MESSAGE`]): the
/// unsupported-for sentence, with the network type the target is on as its one
/// variable part — the value as `NetworkType` spells it, read off the stored
/// cache, because that is the value the request chose the cache's network with.
pub fn migration_target_network_refusal(network_type: &str) -> Option<String> {
    (network_type != MIGRATION_TARGET_NETWORK_TYPE)
        .then(|| format!("Migration is not supported for {network_type} serverless cache."))
}

/// How ElastiCache refuses a `CompleteMigration` on a target whose data
/// migration is not in flight: the cutover it asks for only exists while data is
/// being migrated, and the work that gets a target there is work the service
/// carries out after the call that started it — which is what "retry later"
/// states.
///
/// One sentence, stated once, for the one operation that completes a migration.
pub const MIGRATION_NOT_MIGRATING_MESSAGE: &str =
    "The replication group must be in migrating state to complete the migration. Please retry \
     later.";

/// How ElastiCache refuses a `StartMigration` on a replication group whose
/// status cannot take one: the sentence states the statuses the operation
/// accepts — a group that is provisioned and idle, or one already migrating
/// data — and names neither the group nor the status it is in.
///
/// The state gate of the operation that STARTS a migration, worded for that
/// operation rather than through the general modification refusal, because the
/// statuses it accepts are its own.
pub const MIGRATION_START_STATE_MESSAGE: &str =
    "Replication group must be in available or migrating status to start migration.";

/// How ElastiCache refuses a `TestMigration` on a replication group whose
/// status cannot take one: the sentence states the status the operation accepts
/// — a group that is provisioned and idle, the state a migration into it would
/// be started from — and names neither the group nor the status it is in.
pub const MIGRATION_TEST_STATE_MESSAGE: &str =
    "Replication group must be in available status to test migration.";

/// How ElastiCache refuses an online migration into a replication group whose
/// automatic failover is turned off.
///
/// Migrating live data into a group replaces its primary's data set, and the
/// service only carries that out on a group that can promote a replica in its
/// place, so a group with automatic failover disabled hosts no migration at
/// all — which is what the sentence states, in wholly fixed text, naming
/// neither the group nor the request. Both operations that touch an online
/// migration of a replication group hold it to this precondition
/// (`StartMigration` and `TestMigration`), so the one sentence is stated here.
pub const MIGRATION_NEEDS_AUTO_FAILOVER_MESSAGE: &str =
    "Migration is not supported for auto failover disabled replication group.";

/// How ElastiCache refuses a migration source list that names more than one endpoint:
/// `TestMigration$CustomerNodeEndpointList`'s own rule, stated as the model states it
/// ("List of endpoints from which data should be migrated. List should have only one
/// element") — the sentence alone, with nothing of the request in it.
pub const MIGRATION_ONE_SOURCE_MESSAGE: &str = "List should have only one element.";

/// `MigrationSummary$CutoverMode` when ElastiCache cuts over by itself, which is
/// what `StartMigration$AutoCutover` asks for: "whether ElastiCache
/// automatically attempts to complete the migration after data sync is
/// established".
pub const CUTOVER_MODE_AUTOMATIC: &str = "automatic";

/// How long after a `StartMigration` the data sync it began is ESTABLISHED —
/// the instant from which the migration is in flight and a cutover can be
/// completed.
///
/// `StartMigration$AutoCutover` states the phase this span is: ElastiCache
/// completes a migration "after data sync is established", so establishing the
/// sync is work the service carries out after the call that started it, and the
/// cutover a caller asks for before it is established is refused with
/// [`MIGRATION_NOT_MIGRATING_MESSAGE`], which says to retry later.
///
/// The SPAN is this emulator's OWN choice, and deliberately LONGER than the
/// [`CLUSTER_TRANSITION`] a status change is held for: a cutover's precondition
/// is the one this service tells a client to RETRY for, so the window has to
/// out-last a client's first retries to be observable at all — a client that
/// polls the cutover has to meet the refusal, retry, and then be served. It is
/// stated as a multiple of that span so the two move together, and nothing
/// sleeps for it: the instant it falls due is stored on the record
/// ([`MigrationRecord::established_due`]).
pub const MIGRATION_SYNC_ESTABLISHMENT: Duration =
    Duration::from_millis(CLUSTER_TRANSITION.as_millis() as u64 * 5);

/// `MigrationSummary$CutoverMode` when the caller cuts over itself, with
/// `CompleteMigration`.
pub const CUTOVER_MODE_MANUAL: &str = "manual";

/// The widest TCP port an endpoint can name.
pub const MAX_PORT: i32 = 65_535;

/// The most source endpoints one migration reads from.
///
/// A migration reads one source per shard of the target's keyspace, and a
/// keyspace is partitioned across at most [`MAX_NODE_GROUPS`] shards, so a
/// longer list names no source a target could read from \u2014 which is also what
/// keeps the list a request stores on the migration record bounded.
pub const MAX_SOURCE_ENDPOINTS: usize = MAX_NODE_GROUPS as usize;

/// One endpoint a migration reads data FROM, as a request's
/// `CustomerNodeEndpoint` named it: "the endpoint from which data should be
/// migrated".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEndpointRecord {
    pub address: String,
    pub port: i32,
}

/// One open data migration, held on the resource it migrates INTO.
///
/// A migration is one thing however it was targeted, so there is one record of
/// it: `ServerlessCache$Migration` reports the copy a serverless cache carries
/// ([`ServerlessCacheRecord::migration`]), and the copy a replication group
/// carries ([`ReplicationGroupRecord::migration`]) is what the group's
/// already-under-migration refusal reads \u2014 `ReplicationGroup` models no member
/// for it.
#[derive(Debug, Clone)]
pub struct MigrationRecord {
    /// One of [`MIGRATION_STATUS_PREPARED`], [`MIGRATION_STATUS_SYNCING`],
    /// [`MIGRATION_STATUS_STOPPED`] or [`MIGRATION_STATUS_CUTOVER`].
    pub status: String,
    /// The endpoints data is read from: for a replication group the ones
    /// `StartMigration` named, for a serverless cache the ones
    /// `PrepareMigration` did ("for serverless cache migrations, ElastiCache
    /// uses the endpoint that you provided in `PrepareMigration`").
    pub source_endpoints: Vec<SourceEndpointRecord>,
    /// [`CUTOVER_MODE_AUTOMATIC`] or [`CUTOVER_MODE_MANUAL`], once a
    /// `StartMigration` has said which; a migration that has only been prepared
    /// has not been told yet.
    pub cutover_mode: Option<String>,
    /// When the data sync last started, which is what makes an open migration
    /// datable in the event log.
    pub started_at: Option<SystemTime>,
    /// When the data sync this migration opened is ESTABLISHED, after which it
    /// is in flight and a cutover can be completed; see
    /// [`MIGRATION_SYNC_ESTABLISHMENT`]. `None` for a sync that is in flight
    /// already.
    pub established_due: Option<SystemTime>,
}

impl MigrationRecord {
    /// The migration a `PrepareMigration` sets up: its resources are ready and
    /// no data is moving yet.
    pub fn prepared(source_endpoints: Vec<SourceEndpointRecord>) -> Self {
        Self {
            status: MIGRATION_STATUS_PREPARED.to_string(),
            source_endpoints,
            cutover_mode: None,
            started_at: None,
            established_due: None,
        }
    }

    /// Start (or restart) the data sync, recording which side carries out the
    /// cutover. The sync is in flight from here.
    pub fn begin_sync(&mut self, cutover_mode: &str, now: SystemTime) {
        self.status = MIGRATION_STATUS_SYNCING.to_string();
        self.cutover_mode = Some(cutover_mode.to_string());
        self.started_at = Some(now);
        self.established_due = None;
    }

    /// Start the data sync as work the service still has to ESTABLISH: the sync
    /// is in flight only once `span` has passed
    /// ([`MIGRATION_SYNC_ESTABLISHMENT`]), so a cutover asked for before then is
    /// refused with the sentence that says to retry later.
    pub fn begin_sync_over(&mut self, cutover_mode: &str, now: SystemTime, span: Duration) {
        self.begin_sync(cutover_mode, now);
        self.established_due = Some(now + span);
    }

    /// Stop the data sync, leaving the migration OPEN: "the migration remains
    /// open and the data sync can be restarted", which is what
    /// [`Self::can_begin_sync`] admits from this phase. What the stopped sync
    /// already wrote into the target is why the restart has to say that data
    /// may go.
    pub fn stop_sync(&mut self) {
        self.status = MIGRATION_STATUS_STOPPED.to_string();
        // Nothing is owed on a sync that is not running: the instant the next
        // start schedules is that start's own.
        self.established_due = None;
    }

    /// Whether a data sync can be started from this phase: a prepared migration
    /// has not synced yet and a stopped one "can be restarted", while one
    /// already syncing or in cutover is past that point.
    pub fn can_begin_sync(&self) -> bool {
        self.status == MIGRATION_STATUS_PREPARED || self.status == MIGRATION_STATUS_STOPPED
    }

    /// Whether this migration is MIGRATING: its data sync is in flight
    /// ([`MIGRATION_STATUS_SYNCING`]) or its cutover already under way
    /// ([`MIGRATION_STATUS_CUTOVER`]), which is the phase a `CompleteMigration`
    /// can cut over from. A migration that has only been prepared, or that a
    /// `StopMigration` left stopped, is not migrating: there is no sync to
    /// complete, and the request is refused with
    /// [`MIGRATION_NOT_MIGRATING_MESSAGE`].
    pub fn is_migrating(&self) -> bool {
        self.status == MIGRATION_STATUS_SYNCING || self.status == MIGRATION_STATUS_CUTOVER
    }

    /// Whether this migration is migrating AT `now`: its phase admits a cutover
    /// ([`Self::is_migrating`]) and the sync it opened has been established by
    /// this instant ([`Self::established_due`]).
    ///
    /// The question every gate on an IN-FLIGHT data sync asks, so the operation
    /// that cuts one over and the one that tests a connection cannot disagree
    /// about when a sync is running.
    pub fn is_migrating_at(&self, now: SystemTime) -> bool {
        self.is_migrating() && self.established_due.is_none_or(|due| now >= due)
    }

    /// This record as the modelled `MigrationSummary`.
    ///
    /// `migration_endpoint` is "the standard endpoint of the serverless cache",
    /// which the cache holds once, so it is passed in rather than held a second
    /// time here.
    pub fn to_modeled(&self, migration_endpoint: Endpoint) -> MigrationSummary {
        MigrationSummary {
            status: Some(self.status.clone()),
            migration_endpoint: Some(migration_endpoint),
            cutover_mode: self.cutover_mode.clone(),
        }
    }
}

/// Why `mode` names no TLS mode a migration source can be connected over, or
/// `None` when it names one.
///
/// `SourceTlsConfiguration$SourceTlsMode` is "the TLS mode to use when
/// connecting to the source. Valid values are `none` and `verify-ca`"
/// (`smithy_query(query="shape", shape="SourceTlsConfiguration")`), and those two
/// are the engine's own spellings — which the engine reads without regard to
/// case, so a request naming one of them in any case names that mode and is
/// served. Only a value naming NEITHER is refused, and the sentence states it as
/// the mode the service does not know, naming the value the request sent and no
/// member path: the member the value arrived at is not part of the diagnosis.
///
/// The vocabulary is the model's own (`crate::ops::types::TLS_MODE_VALUES`), so
/// the rule cannot drift from the enum the member targets.
pub fn unknown_tls_mode_refusal(mode: &str) -> Option<String> {
    if crate::ops::types::TLS_MODE_VALUES
        .iter()
        .any(|known| known.eq_ignore_ascii_case(mode))
    {
        return None;
    }
    Some(format!("Unknown TLS mode: {mode}"))
}

/// Validate a request's `CustomerNodeEndpointList` into the endpoints a
/// migration reads from, or answer the sentence the request is refused with.
///
/// The one place a migration's source endpoints are checked, so every migration
/// operation that takes the list ("the list of endpoints from which to migrate
/// data") holds it to the same rule: at least one endpoint, each with an address
/// and a port a TCP endpoint can carry.
pub fn source_endpoints(
    endpoints: &[CustomerNodeEndpoint],
) -> Result<Vec<SourceEndpointRecord>, String> {
    if endpoints.is_empty() {
        return Err(
            "The parameter CustomerNodeEndpointList must be provided and must not be blank."
                .to_string(),
        );
    }
    if endpoints.len() > MAX_SOURCE_ENDPOINTS {
        return Err(format!(
            "Invalid value for CustomerNodeEndpointList: a migration reads from at most \
             {MAX_SOURCE_ENDPOINTS} endpoints."
        ));
    }
    let mut out = Vec::with_capacity(endpoints.len());
    for endpoint in endpoints {
        let address = endpoint.address.as_deref().unwrap_or_default().trim();
        if address.is_empty() {
            return Err(
                "The parameter CustomerNodeEndpoint.Address must be provided and must not be \
                 blank."
                    .to_string(),
            );
        }
        let Some(port) = endpoint.port else {
            return Err(
                "The parameter CustomerNodeEndpoint.Port must be provided and must not be blank."
                    .to_string(),
            );
        };
        if !(1..=MAX_PORT).contains(&port) {
            return Err(format!(
                "Invalid value {port} for Port: must be between 1 and {MAX_PORT}."
            ));
        }
        out.push(SourceEndpointRecord {
            address: address.to_string(),
            port,
        });
    }
    Ok(out)
}
