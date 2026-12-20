// SPDX-License-Identifier: CC0-1.0

//! What the compute target a request names IS — whether it exists in the
//! caller's Region, and which databases it was provisioned with: facts this
//! service RESOLVES rather than holds.
//!
//! The Data API runs a statement on a data warehouse it does not own. A
//! provisioned cluster is a resource of Amazon Redshift and a serverless
//! workgroup one of Amazon Redshift Serverless, so whether there is such an
//! endpoint in the Region the request addressed is a question only those
//! services can answer — and it is asked the way any emulated service reaches
//! another: the AWS SDK driven over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so this crate names
//! no other service's crate.
//!
//! Nothing is invented and nothing is assumed from silence. A control plane that
//! answers that it holds no such cluster or workgroup settles the question
//! ([`TargetResolution::Absent`]); one that cannot be asked at all — an emulator
//! with no Redshift control plane mounted knows of no cluster — leaves it
//! UNDECIDED ([`TargetResolution::Unresolvable`]), and a submit admits the
//! statement rather than refusing it on the strength of a peer that did not
//! answer. The databases a warehouse was created with are read the same way: an
//! owner that was not asked reports none, so none is claimed
//! ([`TargetFacts::provisioned_databases`]).

use super::ConnectionTarget;

/// Whether the warehouse AUTHENTICATES the credentials a request's secret
/// holds, asked of the warehouse's own endpoint.
pub mod login;

/// The Region a request is resolved in when it carries no SigV4 credential
/// scope that names one. Matches the Region the emulator's own clients default
/// to.
const DEFAULT_REGION: &str = "us-east-1";

/// How many workgroups each `ListWorkgroups` page asks for — the modelled
/// maximum (`ListWorkgroupsRequest$maxResults`, range 1..100), so the walk below
/// makes as few calls as it can.
const WORKGROUP_PAGE_SIZE: i32 = 100;

/// How many pages that walk reads before giving up. The cursor comes from
/// Redshift Serverless rather than from this service, so the loop is bounded
/// here: a peer that kept handing out a token can never spin this handler.
const MAX_WORKGROUP_PAGES: usize = 64;

/// What asking the owning control plane about one compute target found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetResolution {
    /// The target names a cluster or workgroup that exists in the Region.
    Exists,
    /// The owning control plane was asked and holds no such cluster or
    /// workgroup, so there is no endpoint for the statement to run on.
    Absent,
    /// The owning control plane could not be asked, so whether the target
    /// exists is UNKNOWN. That is this emulator failing to resolve a fact about
    /// itself, not a caller naming something that does not exist, so the two are
    /// never answered the same way.
    Unresolvable,
}

/// Everything the control plane that OWNS one compute target answers about it.
///
/// A data warehouse is CREATED with a database: a Redshift Serverless workgroup
/// serves the database its namespace was created with (`dbName`) and a
/// provisioned cluster the one its create named (`DBName`). That database is a
/// real database of the warehouse from the moment the warehouse exists, before
/// any statement has run on it, so the Data API's catalogue has to ask the owner
/// for it rather than report only what statements here have built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetFacts {
    /// Whether the target exists in the Region at all.
    pub resolution: TargetResolution,
    /// The databases this service knows the warehouse HAS without a statement
    /// having run on it: the ones its owner reports it was provisioned with, in
    /// the order the owner reports them, and — for a serverless workgroup — the
    /// databases every workgroup serves ([`WORKGROUP_OWN_DATABASES`]). Empty for
    /// a target that does not exist and for one whose owner could not be asked —
    /// nothing is invented from silence.
    pub provisioned_databases: Vec<String>,
    /// The databases of the warehouse a statement has DROPPED, as this service's
    /// own catalogue records them ([`super::database_catalogue`]).
    ///
    /// Held BESIDE the owner's answer rather than subtracted from it, because
    /// the two say different things: what the owner provisioned is what it
    /// answered, and whether it answered at all is what decides a database this
    /// service knows nothing about. Every reader below takes these out.
    pub dropped_databases: Vec<String>,
    /// The ARN of the Amazon Redshift CLUSTER the statement runs on — the
    /// address a statement that ran on this warehouse is reported against.
    ///
    /// A provisioned cluster's ARN is a documented function of its identifier,
    /// Region and account ([`cluster_arn`]). A serverless workgroup is compute
    /// too: its statements run on the cluster the workgroup is provisioned as,
    /// whose identifier is built from the workgroup's own id
    /// ([`serverless_cluster_identifier`]) — so this is that cluster's ARN and
    /// never the workgroup's own, which names a resource of a different service
    /// namespace. `None` when the warehouse could not be named at all: neither
    /// the owner's answer nor the request itself carried what names it.
    pub cluster_arn: Option<String>,
    /// How many SLICES the warehouse's compute has, which is what its storage
    /// system tables report a table's blocks per
    /// ([`super::storage_blocks::cluster_slices`]). A provisioned cluster's
    /// shape is its node type and the number of nodes it runs, both of which its
    /// owner reports; a target whose shape the owner did not report is at the
    /// published floor.
    pub slices: i64,
    /// The unique identifier of the NAMESPACE holding the warehouse's data, as
    /// the control plane that owns the warehouse publishes it: the identifier
    /// terminating a provisioned cluster's `ClusterNamespaceArn` ("the namespace
    /// Amazon Resource Name (ARN) of the cluster") and a serverless namespace's
    /// own `namespaceId` ("the unique identifier of a namespace").
    ///
    /// `None` for a target whose owner could not be asked and for one that
    /// reported no namespace at all — an identifier is never invented from
    /// silence, and the function that reports it then answers NULL.
    pub namespace: Option<String>,
    /// The ADMINISTRATOR the warehouse was created with, as its own control
    /// plane reports it: a provisioned cluster's `MasterUsername` ("the master
    /// user name for the cluster") and the `adminUsername` of the namespace a
    /// serverless workgroup is the compute of ("the username of the
    /// administrator for the first database created in the namespace").
    ///
    /// It is the one account the warehouse itself authenticates a password for,
    /// which is what a login presenting that account's name is judged against
    /// ([`login`]). `None` for a target whose owner could not be asked and for
    /// one that reports none.
    pub admin_user: Option<String>,
    /// Where the warehouse's own SQL endpoint answers, as the same owner
    /// publishes it ([`WarehouseEndpoint`]). `None` for a target whose owner
    /// could not be asked and for one publishing no endpoint yet.
    pub endpoint: Option<WarehouseEndpoint>,
}

/// Where one warehouse answers a database connection: the host and port its own
/// control plane publishes for it — a provisioned cluster's `Endpoint`
/// ("the connection endpoint") and a serverless workgroup's `endpoint`
/// ("the endpoint that is created from the workgroup").
///
/// The pair a client of this emulator really dials, which is why it is read from
/// the owner rather than built here: the owner is what serves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarehouseEndpoint {
    /// The host the endpoint answers on.
    pub host: String,
    /// The port it listens on.
    pub port: u16,
}

impl TargetFacts {
    /// A target the owner answered about in `resolution` and provisioned with no
    /// database this service could read.
    fn without_databases(resolution: TargetResolution) -> Self {
        Self {
            resolution,
            provisioned_databases: Vec::new(),
            dropped_databases: Vec::new(),
            cluster_arn: None,
            slices: super::storage_blocks::cluster_slices(None, 0),
            namespace: None,
            admin_user: None,
            endpoint: None,
        }
    }

    /// The same facts, carrying the ARN of the cluster the warehouse's
    /// statements run on.
    fn with_cluster_arn(mut self, cluster_arn: Option<String>) -> Self {
        self.cluster_arn = cluster_arn;
        self
    }

    /// The same facts, carrying the databases this service's catalogue records
    /// as DROPPED.
    ///
    /// A `DROP DATABASE` that ran on the warehouse took the database away, and
    /// the control plane that provisioned it goes on reporting it — so every
    /// surface that answers from these facts answers from them AFTER this: the
    /// catalogue the Data API lists, the resolution of a statement's `Database`
    /// and the catalogue readers all stop naming a database a statement dropped
    /// (see [`super::database_catalogue`], which holds that record).
    #[must_use]
    pub fn without_dropped(mut self, dropped: &[String]) -> Self {
        self.dropped_databases = dropped.to_vec();
        self
    }

    /// Every database of this warehouse the Data API's catalogue holds: the ones
    /// this emulator opened because a statement ran on them (`held`) and the
    /// ones its owner provisioned it with, less the ones a statement dropped —
    /// in name order, each name once.
    ///
    /// The one list every surface answers from, so that what `ListDatabases`
    /// enumerates and what a statement's `Database` resolves against cannot
    /// disagree.
    #[must_use]
    pub fn catalogue(&self, held: Vec<String>) -> Vec<String> {
        let mut names = catalogue_databases(held, &self.provisioned_databases);
        names.retain(|name| !self.was_dropped(name));
        names
    }

    /// Whether a statement has dropped the database `database` of this
    /// warehouse.
    fn was_dropped(&self, database: &str) -> bool {
        self.dropped_databases
            .iter()
            .any(|dropped| dropped == database)
    }

    /// Whether the warehouse was provisioned with a database of this name, and
    /// no statement has dropped it.
    pub fn provisions_database(&self, database: &str) -> bool {
        !self.was_dropped(database)
            && self
                .provisioned_databases
                .iter()
                .any(|provisioned| provisioned == database)
    }

    /// Whether the owner's answer DECIDES that the warehouse has no database of
    /// this name — the question a statement's `Database` is resolved against.
    ///
    /// Only an owner that answered can decide it: a target whose owner could not
    /// be asked, and one whose owner reported no database at all, leaves the
    /// catalogue UNKNOWN, and a statement is admitted rather than failed on the
    /// strength of a peer that did not answer. `held` are the databases this
    /// service's own catalogue of the warehouse names
    /// ([`ComAmazonawsRedshiftdataRedshiftdataState::database_names`]), which are
    /// databases of it too: a caller that created one may run statements in it.
    ///
    /// A database a statement DROPPED is decided ABSENT, which is why the test
    /// above is on the owner's own answer: the owner answered, so the catalogue
    /// is known, and the drop took the database out of it.
    pub fn decides_database_absent(&self, held: &[String], database: &str) -> bool {
        self.resolution == TargetResolution::Exists
            && !self.provisioned_databases.is_empty()
            && !self
                .catalogue(held.to_vec())
                .iter()
                .any(|name| name == database)
    }
}

/// The ARN of a provisioned cluster:
/// `arn:aws:redshift:<region>:<account>:cluster:<identifier>`.
///
/// Source: the Amazon Redshift Cluster Management Guide, "Constructing an Amazon
/// Redshift Amazon Resource Name (ARN)" —
/// `arn:aws:redshift:region:account-id:cluster:cluster-name`, which is also the
/// example the Redshift model's own `CreateTagsMessage$ResourceName` carries
/// ("arn:aws:redshift:us-east-2:123456789:cluster:t1"). A pure function of the
/// identifier, the Region and this emulator's account, so the Data API names a
/// cluster by the same ARN the service that owns it does.
pub fn cluster_arn(identifier: &str, region: &str) -> String {
    ::engine::emulator_arn("redshift", region, &format!("cluster:{identifier}"))
}

/// The IDENTIFIER an ARN's resource part ends with: the token following its last
/// separator, whichever separator the minting service used.
///
/// The two identifiers read out of an ARN here are both named that way. A
/// namespace is the resource of the ARN its owner publishes it in —
/// `namespace:<identifier>` for a provisioned cluster
/// (`Cluster$ClusterNamespaceArn`) and `namespace/<identifier>` for Amazon
/// Redshift Serverless (`Namespace$namespaceArn`) — and a serverless workgroup
/// likewise carries its own id as the resource of its `Workgroup$workgroupArn`
/// (`workgroup/<workgroupId>`). `None` for a value that carries no identifier at
/// all, so nothing is read out of an empty or truncated ARN.
#[must_use]
pub fn arn_resource_id(arn: &str) -> Option<String> {
    let identifier = arn.rsplit([':', '/']).next().unwrap_or_default().trim();
    (!identifier.is_empty()).then(|| identifier.to_string())
}

/// The identifier of the Amazon Redshift cluster ONE serverless workgroup's
/// compute runs as: `serverless-<account>-<workgroup id>`.
///
/// A workgroup is compute provisioned for a namespace, and the warehouse serving
/// its statements is a Redshift cluster of that identifier — which is why a
/// statement run on a workgroup is reported against a cluster of the `redshift`
/// namespace rather than against the workgroup resource itself (recorded
/// behaviour of the status change a statement publishes). The account is this
/// emulator's own, the one every ARN it mints carries
/// ([`::engine::EMULATOR_ACCOUNT_ID`]).
#[must_use]
pub fn serverless_cluster_identifier(workgroup_id: &str) -> String {
    format!(
        "serverless-{}-{workgroup_id}",
        ::engine::EMULATOR_ACCOUNT_ID
    )
}

/// The message a connection to a database the warehouse has none of fails with.
///
/// The Data API accepts the submission and reports this as the statement's
/// `Error`: the backend the statement was handed to is what answers, and it
/// answers with the fatal line it ends the connection attempt on, naming the
/// database the request asked for.
pub fn absent_database_message(database: &str) -> String {
    format!("FATAL: database \"{database}\" does not exist")
}

/// The databases a Redshift Serverless workgroup serves WHATEVER its namespace
/// was created with, beside the one its `dbName` names: they are databases of
/// the warehouse from the moment it exists, before any statement has run.
///
/// * `awsdatacatalog` is the AWS Glue Data Catalog, which Amazon Redshift
///   exposes as a database of that name — the one a client reaches external
///   (Spectrum, Lake Formation) tables through.
/// * `dev` is Redshift's own first database: the name it gives a namespace's
///   first database when the create names none (`CreateNamespace$dbName`'s
///   default, and `CreateCluster$DBName`'s), and which a namespace created under
///   another name holds all the same — recorded behaviour, read off the
///   `ListDatabases` answer for a workgroup whose namespace was created with a
///   database of its own.
const WORKGROUP_OWN_DATABASES: &[&str] = &["awsdatacatalog", "dev"];

/// Every database of one warehouse the Data API's catalogue holds: the databases
/// this emulator opened because a statement ran on them (`held`), together with
/// the databases the warehouse's own control plane provisioned it with
/// (`provisioned`) — in name order, each name once.
///
/// One place, so that the operations which LIST the catalogue and those which
/// resolve one database against it cannot disagree about which databases a
/// warehouse has.
pub fn catalogue_databases(held: Vec<String>, provisioned: &[String]) -> Vec<String> {
    let mut names = held;
    names.extend(provisioned.iter().cloned());
    names.sort();
    names.dedup();
    names
}

/// The Region this request was signed for, which is the Region its compute
/// target is resolved in. Falls back to [`DEFAULT_REGION`] for an unsigned
/// request.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
}

/// The Amazon Redshift client a provisioned cluster is resolved through.
///
/// `region` is the request's own signing region, so the hop stays in the Region
/// the caller addressed. The client is given the callback's own HTTP client, so
/// the endpoint URL below is only the address that transport routes on IN
/// PROCESS: no socket is opened, no name is resolved and nothing leaves this
/// process. The credentials are the callback's, which sign this in-process hop
/// and never appear in a response.
fn redshift(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_redshift::Client {
    let config = ::aws_sdk_redshift::Config::builder()
        .behavior_version(::aws_sdk_redshift::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_redshift::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://redshift.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or
        // watch for a stalled stream, and each of those would need a sleep
        // implementation this client is not given. The same goes for caching the
        // identity: the credentials the callback hands over are used directly.
        .retry_config(::aws_sdk_redshift::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_redshift::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_redshift::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_redshift::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_redshift::Client::from_conf(config)
}

/// The Amazon Redshift Serverless client a workgroup is resolved through,
/// configured exactly as [`redshift`] is and for the same reasons.
fn redshift_serverless(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_redshiftserverless::Client {
    let config = ::aws_sdk_redshiftserverless::Config::builder()
        .behavior_version(::aws_sdk_redshiftserverless::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_redshiftserverless::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!(
            "https://redshift-serverless.{region}.amazonaws.com"
        ))
        .retry_config(::aws_sdk_redshiftserverless::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_redshiftserverless::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_redshiftserverless::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_redshiftserverless::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_redshiftserverless::Client::from_conf(config)
}

/// The parameter values the WAREHOUSE's engine is running with: the values its
/// own control plane reports as APPLIED to it.
///
/// A provisioned cluster's parameters live in the cluster parameter group it is
/// configured with, and each of them carries the status of the change the
/// cluster has seen: a parameter whose change is "`pending-reboot`: the
/// parameter value will be applied after the cluster reboots"
/// (`ClusterParameterStatus$ParameterApplyStatus`) has NOT reached the engine,
/// so it is left out and the engine's own default stands for it until a restart
/// applies it — which is exactly what makes a static parameter change
/// observable only after a reboot. A serverless workgroup carries its settings
/// on itself (`Workgroup$configParameters`), and they are in force as the
/// workgroup reports them.
///
/// Empty for a target whose owner could not be asked, so nothing is claimed
/// from silence: the published defaults then stand for every parameter
/// ([`super::session_settings`]).
pub async fn engine_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    target: &ConnectionTarget,
) -> std::collections::BTreeMap<String, String> {
    let region = request_region(ctx);
    match target {
        ConnectionTarget::Cluster(identifier) => cluster_settings(ctx, &region, identifier).await,
        ConnectionTarget::Workgroup(name) => workgroup_settings(ctx, &region, name).await,
    }
}

/// The parameters one provisioned cluster's engine is running with.
async fn cluster_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> std::collections::BTreeMap<String, String> {
    let client = redshift(ctx, region);
    let Ok(described) = client
        .describe_clusters()
        .cluster_identifier(identifier)
        .send()
        .await
    else {
        return std::collections::BTreeMap::new();
    };
    let mut settings = std::collections::BTreeMap::new();
    for cluster in described.clusters() {
        for membership in cluster.cluster_parameter_groups() {
            let Some(group) = membership.parameter_group_name() else {
                continue;
            };
            // The parameters this cluster has not seen the change of yet.
            let pending: Vec<&str> = membership
                .cluster_parameter_status_list()
                .iter()
                .filter(|status| {
                    status.parameter_apply_status() == Some(PENDING_REBOOT_APPLY_STATUS)
                })
                .filter_map(::aws_sdk_redshift::types::ClusterParameterStatus::parameter_name)
                .collect();
            let Ok(parameters) = client
                .describe_cluster_parameters()
                .parameter_group_name(group)
                .max_records(PARAMETER_PAGE_SIZE)
                .send()
                .await
            else {
                continue;
            };
            for parameter in parameters.parameters() {
                let (Some(name), Some(value)) =
                    (parameter.parameter_name(), parameter.parameter_value())
                else {
                    continue;
                };
                if pending.contains(&name) {
                    continue;
                }
                settings.insert(name.to_ascii_lowercase(), value.to_string());
            }
        }
    }
    settings
}

/// The parameters one serverless workgroup's engine is running with.
async fn workgroup_settings(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> std::collections::BTreeMap<String, String> {
    let Ok(described) = redshift_serverless(ctx, region)
        .get_workgroup()
        .workgroup_name(name)
        .send()
        .await
    else {
        return std::collections::BTreeMap::new();
    };
    described
        .workgroup()
        .map(|workgroup| {
            workgroup
                .config_parameters()
                .iter()
                .filter_map(|parameter| {
                    Some((
                        parameter.parameter_key()?.to_ascii_lowercase(),
                        parameter.parameter_value()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The apply status of a parameter change the cluster has not seen yet.
const PENDING_REBOOT_APPLY_STATUS: &str = "pending-reboot";

/// How many parameters one page of a group's parameters asks for — the modelled
/// maximum of `DescribeClusterParametersMessage$MaxRecords` (range 20..100), so
/// one call reads as much of the group as a page can hold.
const PARAMETER_PAGE_SIZE: i32 = 100;

/// Resolve `target` against the control plane that owns it.
///
/// Asked BEFORE a submit admits a statement: a statement runs on an endpoint, so
/// a target that resolves to none is a request the service cannot serve. The
/// answer is the owner's, never this service's own state — the Data API holds no
/// cluster and no workgroup of its own.
pub async fn resolve_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    target: &ConnectionTarget,
) -> TargetResolution {
    describe_target(ctx, target).await.resolution
}

/// Whether the compute targets a request NAMED are all decided not to exist in
/// the Region it was signed for — so there is no endpoint for it whichever of
/// them was meant.
///
/// This is asked of a request that named more than one target: the service
/// resolves what the request named before it judges how many were named, so a
/// request whose every named cluster and workgroup is absent is answered as
/// naming no endpoint ([`super::ABSENT_ENDPOINT_MESSAGE`]) rather than as an
/// ambiguous selection — which endpoint it meant does not matter when none of
/// them is there. One that named at least one target that DOES exist has an
/// endpoint to be ambiguous about, so it is answered on its selection.
///
/// Nothing is assumed from silence, exactly as everywhere else here: only an
/// owner that ANSWERED can decide a target absent
/// ([`TargetResolution::Unresolvable`] decides nothing), and a target this
/// emulator could not ask about therefore leaves the request on its selection.
/// `live_session` says whether a `SessionId` the request named is a session this
/// service holds; a session that is live carries its own endpoint, and an
/// operation whose input models no session selector passes `false`.
pub async fn names_only_absent_targets(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request: super::ConnectionRequest<'_>,
    live_session: bool,
) -> bool {
    let mut named = false;
    let warehouses = [
        super::non_empty(request.cluster_identifier).map(ConnectionTarget::Cluster),
        super::non_empty(request.workgroup_name).map(ConnectionTarget::Workgroup),
    ];
    for target in warehouses.into_iter().flatten() {
        named = true;
        if resolve_target(ctx, &target).await != TargetResolution::Absent {
            return false;
        }
    }
    if super::non_empty(request.session_id).is_some() {
        named = true;
        if live_session {
            return false;
        }
    }
    named
}

/// Ask the control plane that owns `target` everything this service needs to
/// know about it: whether it exists, and the databases it was provisioned with.
///
/// One round of questions per request, so an operation that both admits a
/// request on the target's existence and reads its catalogue asks the owner
/// once.
pub async fn describe_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    target: &ConnectionTarget,
) -> TargetFacts {
    let region = request_region(ctx);
    match target {
        ConnectionTarget::Cluster(identifier) => describe_cluster(ctx, &region, identifier).await,
        ConnectionTarget::Workgroup(name) => describe_workgroup(ctx, &region, name).await,
    }
}

/// Resolve one `ClusterIdentifier` against Amazon Redshift.
///
/// `DescribeClusters` answers `ClusterNotFoundFault` for an identifier that
/// "does not refer to an existing cluster", which is exactly this question; any
/// OTHER failure says nothing about whether the cluster exists, so it leaves the
/// question undecided.
/// Its `DBName` — "the name of the initial database that was created when the
/// cluster was created" — is the database the cluster holds from the moment it
/// exists, so it is reported beside the resolution, together with the SHAPE of
/// its compute: its `NodeType` and `NumberOfNodes` are what decide how many
/// slices it spreads a table over.
async fn describe_cluster(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> TargetFacts {
    let answer = redshift(ctx, region)
        .describe_clusters()
        .cluster_identifier(identifier)
        .send()
        .await;
    // A cluster's ARN is a documented function of its identifier, Region and
    // account, so it is the same string whatever the owner answers.
    let arn = Some(cluster_arn(identifier, region));
    match answer {
        Ok(answer) => TargetFacts {
            resolution: TargetResolution::Exists,
            provisioned_databases: answer
                .clusters()
                .iter()
                .filter_map(::aws_sdk_redshift::types::Cluster::db_name)
                .map(str::to_string)
                .collect(),
            // What the owner answered; the drops this service records are taken
            // out of it by the operation that read these facts
            // ([`TargetFacts::without_dropped`]).
            dropped_databases: Vec::new(),
            cluster_arn: arn,
            slices: answer
                .clusters()
                .iter()
                .map(|cluster| {
                    super::storage_blocks::cluster_slices(
                        cluster.node_type(),
                        cluster.number_of_nodes().unwrap_or_default(),
                    )
                })
                .max()
                .unwrap_or_else(|| super::storage_blocks::cluster_slices(None, 0)),
            // The identifier of the namespace holding this cluster's data, as
            // its owner publishes it: the token its `ClusterNamespaceArn` ends
            // with. Read from the owner's answer rather than derived here,
            // because the namespace is the owner's to mint and this service
            // holds no cluster of its own.
            namespace: answer
                .clusters()
                .iter()
                .filter_map(::aws_sdk_redshift::types::Cluster::cluster_namespace_arn)
                .find_map(arn_resource_id),
            // The cluster's master user and the connection endpoint it
            // publishes, both as the owner reports them: the account the
            // warehouse authenticates a password for, and where it answers one.
            admin_user: answer
                .clusters()
                .iter()
                .find_map(::aws_sdk_redshift::types::Cluster::master_username)
                .map(str::to_string),
            endpoint: answer
                .clusters()
                .iter()
                .filter_map(::aws_sdk_redshift::types::Cluster::endpoint)
                .find_map(|endpoint| published_endpoint(endpoint.address(), endpoint.port())),
        },
        Err(error) => {
            if error
                .as_service_error()
                .is_some_and(::aws_sdk_redshift::operation::describe_clusters::DescribeClustersError::is_cluster_not_found_fault)
            {
                return TargetFacts::without_databases(TargetResolution::Absent)
                    .with_cluster_arn(arn);
            }
            // Visible at default verbosity: a statement admitted because the
            // owner could not be asked reads exactly like one admitted because
            // the cluster is really there, so the degraded path says so rather
            // than passing quietly.
            ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the cluster a statement names could not be resolved"
            );
            TargetFacts::without_databases(TargetResolution::Unresolvable).with_cluster_arn(arn)
        }
    }
}

/// Where a warehouse answers, out of the `address` and `port` its owner
/// published for it: `None` unless the owner reported BOTH, because a host
/// without a port and a port without a host are no address a client can dial,
/// and nothing here is completed from a default the owner did not state.
fn published_endpoint(address: Option<&str>, port: Option<i32>) -> Option<WarehouseEndpoint> {
    let host = address.map(str::trim).filter(|host| !host.is_empty())?;
    let port = u16::try_from(port?).ok().filter(|port| *port > 0)?;
    Some(WarehouseEndpoint {
        host: host.to_string(),
        port,
    })
}

/// Resolve one `WorkgroupName` against Amazon Redshift Serverless, and read the
/// databases of the NAMESPACE it serves.
///
/// A workgroup is compute; its databases belong to the namespace it is attached
/// to, whose `dbName` is "the name of the first database created in the
/// namespace" — so the workgroup is resolved first and its namespace then asked
/// for that database. Beside it stand the databases a serverless namespace holds
/// WHATEVER its create named ([`WORKGROUP_OWN_DATABASES`]).
async fn describe_workgroup(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> TargetFacts {
    let resolved = resolve_workgroup(ctx, region, name).await;
    // The workgroup's own ARN, as the serverless control plane that owns it
    // minted it — or, for a target that owner could not be asked about, as the
    // request that named the workgroup BY its ARN carried it. It ends with the
    // workgroup's own id, which is what names the cluster below.
    let workgroup_arn = resolved
        .arn
        .clone()
        .or_else(|| name.starts_with("arn:").then(|| name.to_string()));
    // What the workgroup's statements really run on: the cluster its compute is
    // provisioned as, named from the workgroup's own id
    // ([`serverless_cluster_identifier`]) — taken from the owner's answer, and
    // otherwise from the ARN that names the workgroup.
    let cluster = resolved
        .id
        .clone()
        .or_else(|| workgroup_arn.as_deref().and_then(arn_resource_id))
        .map(|workgroup_id| cluster_arn(&serverless_cluster_identifier(&workgroup_id), region));
    if resolved.resolution != TargetResolution::Exists {
        return TargetFacts::without_databases(resolved.resolution).with_cluster_arn(cluster);
    }
    let mut provisioned_databases: Vec<String> = WORKGROUP_OWN_DATABASES
        .iter()
        .map(|database| (*database).to_string())
        .collect();
    let mut namespace_identifier = None;
    let mut admin_user = None;
    if let Some(namespace) = resolved.namespace {
        let read = namespace_facts(ctx, region, &namespace).await;
        provisioned_databases.extend(read.databases);
        namespace_identifier = read.identifier;
        admin_user = read.admin_user;
    }
    TargetFacts {
        resolution: resolved.resolution,
        provisioned_databases,
        // As for a cluster: what the owner answered, with the drops this service
        // records taken out by the operation that read these facts.
        dropped_databases: Vec::new(),
        cluster_arn: cluster,
        // Redshift Serverless publishes no node type for a workgroup's compute,
        // so its slices are at the published floor.
        slices: super::storage_blocks::cluster_slices(None, 0),
        // The identifier of the namespace the workgroup is the compute of, as
        // the control plane that owns that namespace minted it.
        namespace: namespace_identifier,
        // The administrator of that namespace — "the username of the
        // administrator for the first database created in the namespace" — and
        // the endpoint the WORKGROUP publishes, which is where a connection as
        // that administrator is made.
        admin_user,
        endpoint: resolved.endpoint,
    }
}

/// What asking Amazon Redshift Serverless about one workgroup found: whether it
/// exists, the namespace it serves, and its own ARN.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedWorkgroup {
    resolution: TargetResolution,
    namespace: Option<String>,
    arn: Option<String>,
    /// The unique identifier its owner minted for it (`Workgroup$workgroupId`),
    /// which names the cluster its compute runs as
    /// ([`serverless_cluster_identifier`]).
    id: Option<String>,
    /// The endpoint the workgroup publishes (`Workgroup$endpoint`), where a
    /// session on it is opened.
    endpoint: Option<WarehouseEndpoint>,
}

impl ResolvedWorkgroup {
    /// A workgroup the owner answered about in `resolution` and reported nothing
    /// else of.
    fn unresolved(resolution: TargetResolution) -> Self {
        Self {
            resolution,
            namespace: None,
            arn: None,
            id: None,
            endpoint: None,
        }
    }
}

/// Resolve one `WorkgroupName` against Amazon Redshift Serverless, and answer
/// the namespace the workgroup belongs to when it resolves.
///
/// `WorkgroupNameString` admits the workgroup's NAME or its ARN, and the
/// serverless control plane addresses a workgroup by name — so a name is asked
/// for directly (`GetWorkgroup`, whose `ResourceNotFoundException` settles the
/// question) and an ARN is matched against the workgroups the Region holds.
async fn resolve_workgroup(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> ResolvedWorkgroup {
    if name.starts_with("arn:") {
        return resolve_workgroup_arn(ctx, region, name).await;
    }
    let answer = redshift_serverless(ctx, region)
        .get_workgroup()
        .workgroup_name(name)
        .send()
        .await;
    match answer {
        Ok(answer) => ResolvedWorkgroup {
            resolution: TargetResolution::Exists,
            namespace: answer
                .workgroup()
                .and_then(::aws_sdk_redshiftserverless::types::Workgroup::namespace_name)
                .map(str::to_string),
            arn: answer
                .workgroup()
                .and_then(::aws_sdk_redshiftserverless::types::Workgroup::workgroup_arn)
                .map(str::to_string),
            id: answer
                .workgroup()
                .and_then(::aws_sdk_redshiftserverless::types::Workgroup::workgroup_id)
                .map(str::to_string),
            endpoint: answer
                .workgroup()
                .and_then(::aws_sdk_redshiftserverless::types::Workgroup::endpoint)
                .and_then(|endpoint| published_endpoint(endpoint.address(), endpoint.port())),
        },
        Err(error) => {
            if error
                .as_service_error()
                .is_some_and(::aws_sdk_redshiftserverless::operation::get_workgroup::GetWorkgroupError::is_resource_not_found_exception)
            {
                return ResolvedWorkgroup::unresolved(TargetResolution::Absent);
            }
            ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the workgroup a statement names could not be resolved"
            );
            ResolvedWorkgroup::unresolved(TargetResolution::Unresolvable)
        }
    }
}

/// What one serverless NAMESPACE answers about itself, as the control plane that
/// owns it reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct NamespaceFacts {
    /// The databases it was created with: its `dbName`.
    databases: Vec<String>,
    /// Its own unique identifier (`Namespace$namespaceId`).
    identifier: Option<String>,
    /// Its administrator (`Namespace$adminUsername`), the account the warehouse
    /// behind it authenticates a password for.
    admin_user: Option<String>,
}

/// What one serverless NAMESPACE was created with — its `dbName` — and the
/// identifier the control plane that owns it minted for it, read from that
/// control plane. Empty when it could not be asked: neither a database nor an
/// identifier is ever invented from silence.
async fn namespace_facts(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    namespace: &str,
) -> NamespaceFacts {
    let answer = redshift_serverless(ctx, region)
        .get_namespace()
        .namespace_name(namespace)
        .send()
        .await;
    match answer {
        Ok(answer) => NamespaceFacts {
            databases: answer
                .namespace()
                .and_then(::aws_sdk_redshiftserverless::types::Namespace::db_name)
                .map(str::to_string)
                .into_iter()
                .collect(),
            identifier: answer
                .namespace()
                .and_then(::aws_sdk_redshiftserverless::types::Namespace::namespace_id)
                .map(str::to_string),
            admin_user: answer
                .namespace()
                .and_then(::aws_sdk_redshiftserverless::types::Namespace::admin_username)
                .map(str::to_string),
        },
        Err(error) => {
            ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the namespace a workgroup serves could not be read, so the databases it was \
                 created with and the identifier it carries are unknown"
            );
            NamespaceFacts::default()
        }
    }
}

/// Resolve a workgroup named by ARN: the Region's workgroups are walked and
/// their own ARNs compared, so the ARN form and the name form resolve to the
/// same workgroup — and to the same namespace. A walk that cannot be completed
/// leaves the question undecided, exactly as an unanswerable `GetWorkgroup`
/// does.
async fn resolve_workgroup_arn(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> ResolvedWorkgroup {
    let client = redshift_serverless(ctx, region);
    let mut token: Option<String> = None;
    for page_number in 0..MAX_WORKGROUP_PAGES {
        let answer = client
            .list_workgroups()
            .max_results(WORKGROUP_PAGE_SIZE)
            .set_next_token(token)
            .send()
            .await;
        let page = match answer {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    %region,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the Region's workgroups could not be read, so the workgroup a statement \
                     names by ARN is unresolved"
                );
                return ResolvedWorkgroup::unresolved(TargetResolution::Unresolvable);
            }
        };
        if let Some(workgroup) = page
            .workgroups()
            .iter()
            .find(|workgroup| workgroup.workgroup_arn() == Some(arn))
        {
            return ResolvedWorkgroup {
                resolution: TargetResolution::Exists,
                namespace: workgroup.namespace_name().map(str::to_string),
                arn: workgroup.workgroup_arn().map(str::to_string),
                id: workgroup.workgroup_id().map(str::to_string),
                endpoint: workgroup
                    .endpoint()
                    .and_then(|endpoint| published_endpoint(endpoint.address(), endpoint.port())),
            };
        }
        token = page.next_token().map(str::to_string);
        if token.is_none() {
            return ResolvedWorkgroup::unresolved(TargetResolution::Absent);
        }
        if page_number + 1 == MAX_WORKGROUP_PAGES {
            ::tracing::warn!(
                pages = MAX_WORKGROUP_PAGES,
                "stopped reading workgroups at the page bound, so the workgroup a statement \
                 names by ARN is unresolved"
            );
        }
    }
    ResolvedWorkgroup::unresolved(TargetResolution::Unresolvable)
}
