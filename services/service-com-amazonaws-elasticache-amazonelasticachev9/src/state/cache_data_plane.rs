// SPDX-License-Identifier: CC0-1.0

//! The DATA PLANE of a cache: the socket a client of a cache cluster, a replication group
//! or a serverless cache connects to, the keyspace behind it, and the address the control
//! plane publishes for it.
//!
//! An endpoint a service advertises is an address the service ANSWERS on. A name under
//! ElastiCache's own DNS zone resolves to nothing on the machine this emulator runs on, so
//! a cache that reported one published an address no client could reach — the one thing a
//! published endpoint must never be. So every cache this emulator creates is given a
//! socket of the EMULATOR's own, opened through the core
//! (`engine.listeners()`, which owns the socket, the bind interface, the port range, the
//! TLS and the connection caps), and the address that socket is dialable on is what the
//! cache's `Endpoint` / `ConfigurationEndpoint` / `PrimaryEndpoint` leads to. A client dials
//! exactly what it was told, and what answers there is the server of the wire THAT cache's
//! clients speak: the RESP server [`resp_wire`] serves out of the keyspace [`keyspace`] holds,
//! or the Memcached text protocol [`memcached_wire`] serves out of the items
//! [`memcached_items`] holds.
//!
//! Which socket a cache gets:
//!
//! * a CACHE CLUSTER running Valkey / Redis OSS gets one per cluster, which is its node's
//!   endpoint and its configuration endpoint;
//! * a MEMCACHED cache cluster gets one per NODE, each over the items that node alone holds —
//!   which is what a Memcached cluster is: several servers that replicate nothing, so a key
//!   stored on one is answered by that one — and one more for its CONFIGURATION endpoint, "a
//!   Memcached cluster endpoint which can be used by an application to connect to any node in
//!   the cluster", which answers out of the node it is published at and lists every node of the
//!   cluster to an auto-discovery client;
//! * a REPLICATION GROUP's members each get their own, over ONE keyspace — which is what
//!   replication is: the group's primary endpoint is the socket of the member currently
//!   holding the primary role, its reader endpoint one of the replicas', and a session on a
//!   replica may read and not write (the engine's own `-READONLY`);
//! * a SERVERLESS CACHE gets TWO, always TLS, because that is the only way ElastiCache
//!   serves one: one per published endpoint, the writer's and the reader's, over the one
//!   keyspace. Each endpoint publishes the pair ITS OWN socket answers at, so the two roles of one
//!   cache and the caches of one account are told apart by their own pairs and a client dialling
//!   either reaches the role it was published for.
//!
//! The socket's life is the cache's: the handle lives on the store under the cache's own
//! key, and dropping it (the delete) closes the port and severs every connection on it.
//!
//! WHICH ADDRESS and WHICH PORT a cache publishes:
//!
//! * the PORT is the one that cache's ENGINE accepts connections on — the `Port` the create
//!   configured, or the engine's own default where it named none — because `Endpoint$Port` is "the
//!   port number that the cache engine is listening on" and the port a cache answers on is a
//!   property of the CACHE, not of the process serving it: the same figure on every endpoint of one
//!   cache, on every read and on every run, which is also the figure a client's SECURITY GROUP rule
//!   guarding the cache names ([`node_admission`] reads the rules against it). A SERVERLESS cache,
//!   whose create carries no `Port` member, keeps the pair its sockets answer at
//!   ([`super::serverless_endpoint_ports`] is the engine's own pair for its two roles);
//! * the ADDRESS is one this emulator answers that endpoint at. AWS gives every endpoint of a cache
//!   a NAME of its own — a node's own name, the `.cfg` name of a cluster's configuration endpoint,
//!   the writer's and the reader's name of a group's roles — so a client that keys a topology by
//!   address (a cluster-aware client reading `CLUSTER SLOTS`, following `-MOVED`, an
//!   auto-discovery client reading `config get cluster`) needs as many endpoints as there are
//!   nodes; since the port is the cache's and not the socket's, the ADDRESS is what tells them
//!   apart, so each endpoint is published at its OWN address in the loopback block the core bound
//!   its sockets on ([`own_node_address`], [`published_endpoint_host`]).
//!
//! A cache endpoint is reachable from inside the cache's VPC, as on AWS, and the register of the
//! planes this emulator serves ([`::service_common::dialable_data_planes`]) is where a client there
//! reaches it: the published pair, the names that VPC's own resolver answers for the endpoint
//! ([`super::vpc_cache_node_names`]), the address the node's interface holds there and the pair the
//! socket itself answers at are all recorded as addresses that ONE node's plane answers at. So a
//! client inside the VPC either dials the pair it was handed or resolves the name first and dials
//! that, and either way reaches this cache's own server — with the security groups guarding it
//! deciding that connection before it is established.
//!
//! Never a hostname nothing answers for: a name this service publishes is one its own records
//! resolve inside the cache's VPC AND one this emulator serves the cache at.
//!
//! The same RESP server also answers the connections an IN-PROCESS client of this emulator
//! opens to the published address ([`::service_common::dialable_data_planes`]): the client that
//! reads a cache endpoint out of the control plane and dials it may be code this emulator itself
//! runs — the handler of a function attached to the cache's VPC, which opens no socket of the
//! host — and what answers it there is this cache's own server over this cache's own keyspace,
//! not a second one.
//!
//! WHICH client is served there is the cache's own SECURITY GROUPS' to say, read on every
//! connection ([`node_admission`]): a cache placed in a VPC of the account is reached through
//! an interface those groups govern, so a connection no inbound rule of them admits is dropped
//! — closed with nothing served — rather than answered, and a rule authorized or revoked
//! changes what the next connection gets while the sessions already open carry on.

pub mod access_control;
pub mod admitted_plane;
pub mod commands;
pub(crate) mod global_replication;
pub mod iam_authentication;
pub mod keyspace;
pub mod memcached_items;
pub mod memcached_wire;
pub mod node_admission;
pub mod resp_frame;
pub mod resp_wire;
pub mod role_routing;
pub mod scripting;
pub mod slot_routing;
pub mod slow_log;
pub mod transactions;

use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use access_control::AccessRules;
use keyspace::{Keyspace, Limits};
use slow_log::{SlowLog, SlowLogDelivery, SlowLogPolicy};

/// The register of the data planes this emulator SERVES, where every cache's own plane is
/// recorded under the pair the control plane publishes for it ([`open_cache_data_plane`]).
///
/// Re-exported with this service's state because it is the ONE reading of what answers at a
/// published cache endpoint: a component of this emulator that holds this crate — the code it
/// runs inside the cache's VPC, which is the vantage point such an endpoint is reachable from —
/// resolves a published pair through it rather than through a copy of its own.
pub use ::service_common::dialable_data_planes;

/// The address one cache's own socket answers on, as the control plane publishes it.
///
/// The port comes from the core listener and the host from the interface the core bound it
/// on, never from a `format!` of a service hostname: it is an address a client of this
/// emulator can reach the cache at — one a connection to that socket is accepted at. A cache
/// placed in a VPC of the account is published at its NODE's own spelling of that same
/// interface where the socket's bind accepts a connection there ([`own_node_address`]),
/// because each node of such a cache is reached at an endpoint of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedEndpoint {
    pub host: String,
    pub port: i32,
}

/// The keyspace handle shared between the cache's state record and every session on its
/// socket.
pub type SharedKeyspace = Arc<Mutex<Keyspace>>;

/// WHICH wire a cache's socket answers, and the DATA it serves: the protocol its clients speak.
///
/// A cache endpoint is an address a client DIALS, and what answers there has to be the
/// protocol that client speaks — so the engine a cache runs decides the server its socket is
/// given, and a cache is never served a wire its clients cannot read. Each wire carries its
/// own data: a keyspace the RESP server reads, the items a Memcached node holds.
#[derive(Debug, Clone)]
pub enum CacheWire {
    /// The RESP server [`resp_wire`] serves: the wire a Valkey or Redis OSS client speaks,
    /// over the keyspace named — the data this socket serves, and `None` for a cache that
    /// starts empty.
    Resp(Option<SharedKeyspace>),
    /// The Memcached text protocol [`memcached_wire`] serves, auto-discovery included, over
    /// the items named — the items of the node this socket is being opened for, or a fresh
    /// store (`None`) for a node that has none yet.
    Memcached(Option<memcached_wire::SharedItems>),
}

/// The server ONE cache socket answers with: the wire [`CacheWire`] chose.
///
/// One concrete handler rather than a boxed trait object, because the core's listener and the
/// register of in-process planes each take a handler of a KNOWN type — so both ends of one
/// cache's address are the same server over the same data.
enum CacheServer {
    Resp(resp_wire::RespWire),
    Memcached(memcached_wire::MemcachedWire),
}

impl ::emulator_server::NativeHandler for CacheServer {
    fn serve(
        &self,
        conn: ::emulator_server::ListenerConn,
    ) -> ::std::pin::Pin<Box<dyn ::std::future::Future<Output = ()> + Send>> {
        match self {
            Self::Resp(served) => served.serve(conn),
            Self::Memcached(served) => served.serve(conn),
        }
    }
}

/// The slow log of ONE node, shared by every session on that node's socket.
///
/// Per SOCKET rather than per keyspace: the members of a replication group read and write
/// one keyspace, but the slow log is the log of what ONE node executed, which is also the
/// node a delivered record names.
pub type SharedSlowLog = Arc<Mutex<SlowLog>>;

/// The cache of loaded SCRIPTS of ONE node, shared by every session on that node's socket.
///
/// Per SOCKET rather than per keyspace, as the slow log is: a script cache belongs to the
/// node the body was loaded on, and this engine does not propagate a loaded script to the
/// other nodes of a cache, so a client that wants a script on every node loads it on every
/// node ([`scripting`]).
pub type SharedScripts = Arc<Mutex<scripting::ScriptCache>>;

/// The SigV4 signing name of this service, which is what the in-process register names as
/// the service answering at an address this service opened a listener at
/// (`smithy_query(query="service_info")`: `sigv4Name: elasticache`).
pub(super) const SIGNING_NAME: &str = "elasticache";

/// Lock a keyspace, recovering from a poisoned lock the way the engine's own state handle
/// does: one session that panicked must not wedge the cache for every later client.
pub fn lock_keyspace(keyspace: &SharedKeyspace) -> std::sync::MutexGuard<'_, Keyspace> {
    keyspace.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lock a node's slow log, recovering from a poisoned lock as [`lock_keyspace`] does.
pub fn lock_slow_log(slow_log: &SharedSlowLog) -> std::sync::MutexGuard<'_, SlowLog> {
    slow_log.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lock a node's script cache, recovering from a poisoned lock as [`lock_keyspace`] does.
pub fn lock_scripts(scripts: &SharedScripts) -> std::sync::MutexGuard<'_, scripting::ScriptCache> {
    scripts.lock().unwrap_or_else(PoisonError::into_inner)
}

/// WHICH cache a socket serves, as a session resolves it against the store on every
/// command — so a change the control plane makes (a failover, a user group modified, a
/// parameter changed) is in force on the sessions already open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheIdentity {
    /// A standalone cache cluster: the socket is its node's endpoint.
    CacheCluster { cache_cluster_id: String },
    /// ONE NODE of a standalone cache cluster whose nodes are each served by a socket of
    /// their own: a Memcached cluster, whose nodes replicate nothing, so each of them holds
    /// its own items behind its own endpoint ([`memcached_wire`]).
    CacheClusterNode {
        cache_cluster_id: String,
        cache_node_id: String,
    },
    /// The CONFIGURATION endpoint of such a cluster: "a Memcached cluster endpoint which can
    /// be used by an application to connect to any node in the cluster".
    ///
    /// An endpoint of the CLUSTER rather than of a node, so it is published at an address of
    /// its own — and what answers there is one of the cluster's nodes, over that node's own
    /// items, which is what AWS's own configuration endpoint resolves to.
    CacheClusterConfiguration { cache_cluster_id: String },
    /// One member cluster of a replication group.
    ReplicationGroupMember {
        replication_group_id: String,
        cache_cluster_id: String,
    },
    /// A serverless cache, at the endpoint its writes go to.
    ServerlessCache { name: String },
    /// A serverless cache, at its READER endpoint: the same cache over the same keyspace,
    /// reached on a socket of its own, where a session may read and not write.
    ///
    /// A serverless cache publishes two endpoints, one per role, so each role is a socket
    /// of its own and a client reaches the role it asked for.
    ServerlessCacheReader { name: String },
}

/// One cache's data plane, as the store holds it: the keyspace, and the socket's handle.
///
/// Dropping it closes the port, so it is held for exactly as long as the cache it belongs
/// to.
pub struct CacheDataPlane {
    /// The address this cache answers on, which the control plane publishes.
    endpoint: ServedEndpoint,
    /// The cache's data. Shared with every session on the socket.
    keyspace: SharedKeyspace,
    /// The items a MEMCACHED node's socket serves, shared with every session on it; `None`
    /// for a socket serving the RESP wire, whose data is the keyspace above.
    items: Option<memcached_wire::SharedItems>,
    /// The socket itself. Never read: it is held because dropping it closes the port.
    _listener: ::emulator_server::ResourceListener,
    /// The record that makes the published address one an IN-PROCESS client of this
    /// emulator can open a RESP session on — the same RESP server as the socket's, over
    /// this same keyspace. Never read: it is held because dropping it withdraws the
    /// address, exactly as dropping the listener closes the port. `None` on an engine that
    /// vends no such register.
    _dialable: Option<::service_common::dialable_data_planes::OpenedPlanes>,
}

impl std::fmt::Debug for CacheDataPlane {
    /// Everything about this record that is not a live socket: where it answers and how
    /// much its keyspace holds. `ResourceListener` is not `Debug`.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CacheDataPlane")
            .field("endpoint", &self.endpoint)
            .field("used_bytes", &lock_keyspace(&self.keyspace).used_bytes())
            .finish_non_exhaustive()
    }
}

impl CacheDataPlane {
    /// The address a client reaches this cache at.
    pub fn endpoint(&self) -> &ServedEndpoint {
        &self.endpoint
    }

    /// The cache's keyspace, for the control-plane operations that read or write the data
    /// itself (a snapshot of it, a restore into it).
    pub fn keyspace(&self) -> &SharedKeyspace {
        &self.keyspace
    }

    /// The items a Memcached node's socket serves, for the caller that gives a SECOND socket
    /// of the same node's data — the cluster's configuration endpoint, which answers out of
    /// the node it is published at ([`serve_memcached_nodes`]).
    pub fn items(&self) -> Option<&memcached_wire::SharedItems> {
        self.items.as_ref()
    }
}

/// The sockets this emulator has open for its caches, keyed by the cache they serve.
///
/// Kept beside the cache records rather than on them, because a record is a cloneable
/// value and a live socket is not. The key is [`data_plane_key`], built from the same
/// identity the record is held under, so there is exactly one entry per served cache.
#[derive(Debug, Default)]
pub struct CacheDataPlanes {
    /// Lowercase datastore names with a delayed cross-region copy pending.
    pending_sync: std::collections::BTreeSet<String>,
    open: BTreeMap<String, CacheDataPlane>,
    /// The records that make the two ROLE names of a replication group addresses this emulator
    /// answers at, keyed by the group's own id ([`role_routing`]). Held here rather than on a
    /// member's plane because a role name belongs to the GROUP: a replica added or dropped
    /// changes which member answers there and never whether the name resolves.
    roles: BTreeMap<String, Vec<::service_common::dialable_data_planes::OpenedPlanes>>,
}

impl CacheDataPlanes {
    /// The data plane of the cache `identity` names, if this emulator opened one for it.
    pub fn get(&self, identity: &CacheIdentity) -> Option<&CacheDataPlane> {
        self.open.get(&data_plane_key(identity))
    }

    /// Hold `plane` as the data plane of the cache `identity` names, closing whatever was
    /// held for it before.
    pub fn insert(&mut self, identity: &CacheIdentity, plane: CacheDataPlane) {
        self.open.insert(data_plane_key(identity), plane);
    }

    /// Close the data plane of the cache `identity` names: the port and every connection
    /// on it go with the handle.
    pub fn remove(&mut self, identity: &CacheIdentity) -> Option<CacheDataPlane> {
        self.open.remove(&data_plane_key(identity))
    }

    /// How many sockets are open, which is what bounds this map: one per served cache.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// The records holding the role names of the replication group `replication_group_id` open,
    /// or `None` for a group whose names are not recorded ([`role_routing`]).
    pub fn group_roles(
        &self,
        replication_group_id: &str,
    ) -> Option<&Vec<::service_common::dialable_data_planes::OpenedPlanes>> {
        self.roles.get(replication_group_id)
    }

    /// Hold `records` as the ones answering the role names of `replication_group_id`, withdrawing
    /// whatever was held for it before.
    pub fn set_group_roles(
        &mut self,
        replication_group_id: &str,
        records: Vec<::service_common::dialable_data_planes::OpenedPlanes>,
    ) {
        self.roles.insert(replication_group_id.to_string(), records);
    }

    /// Withdraw the role names of `replication_group_id` — the delete, which takes them with the
    /// group exactly as the member sockets go with their handles.
    pub fn remove_group_roles(&mut self, replication_group_id: &str) {
        self.roles.remove(replication_group_id);
    }
}

/// A COPY of what `source` holds, with the expiries the clock has already made due left
/// out of it.
///
/// This is what a SNAPSHOT of a cache is — "a copy of an entire cache at a specific moment
/// in time" — and what a cache RESTORED from one starts with: an independent keyspace, so a
/// later write to either side does not reach the other, and a key whose expiry had passed
/// when the copy was taken was already gone and is not captured.
pub fn copied_keyspace(source: &SharedKeyspace, now: SystemTime) -> SharedKeyspace {
    let mut copy = Keyspace::copied_from(&lock_keyspace(source));
    copy.expire_due(now);
    Arc::new(Mutex::new(copy))
}

/// The data set the serverless cache `name` holds at `now`, as a snapshot of it: a copy of
/// the keyspace behind its socket, or an empty one for a cache this emulator serves no data
/// plane for.
///
/// The LIVE keyspace is only read here: the copy is what the expiry sweep and every later
/// write happen on, so taking a snapshot changes nothing a client of the source cache sees.
pub fn captured_serverless_cache_data(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    name: &str,
    now: SystemTime,
) -> SharedKeyspace {
    let identity = CacheIdentity::ServerlessCache {
        name: name.to_string(),
    };
    match store.cache_data_planes.get(&identity) {
        Some(plane) => copied_keyspace(plane.keyspace(), now),
        None => Arc::new(Mutex::new(Keyspace::default())),
    }
}

/// The data set the cache cluster `cache_cluster_id` holds at `now`, as a snapshot of it —
/// [`captured_serverless_cache_data`] for the other kind of cache a snapshot is taken of.
///
/// WHICH socket's keyspace that is follows the cluster's own record: a member of a
/// replication group reads and writes the GROUP's keyspace, so a snapshot taken from such a
/// member captures what the group holds, and a standalone cluster's own. A cluster this
/// emulator serves no data plane for (one running Memcached, or one created on an engine
/// that vends no listeners) holds an empty one, which is the data set it can report.
///
/// The LIVE keyspace is only read here; the COPY is what the snapshot keeps, so taking one
/// changes nothing a client of the source cluster sees.
pub fn captured_cache_cluster_data(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    cache_cluster_id: &str,
    now: SystemTime,
) -> SharedKeyspace {
    let identity = store
        .cache_clusters
        .get(cache_cluster_id)
        .map(|cluster| match cluster.replication_group_id.as_deref() {
            Some(group) => CacheIdentity::ReplicationGroupMember {
                replication_group_id: group.to_string(),
                cache_cluster_id: cache_cluster_id.to_string(),
            },
            None => CacheIdentity::CacheCluster {
                cache_cluster_id: cache_cluster_id.to_string(),
            },
        });
    match identity.and_then(|identity| store.cache_data_planes.get(&identity)) {
        Some(plane) => copied_keyspace(plane.keyspace(), now),
        None => Arc::new(Mutex::new(Keyspace::default())),
    }
}

/// An empty data set, for a caller that holds no cache to capture one from.
pub fn empty_keyspace() -> SharedKeyspace {
    Arc::new(Mutex::new(Keyspace::default()))
}

/// The key one cache's data plane is held under.
fn data_plane_key(identity: &CacheIdentity) -> String {
    match identity {
        CacheIdentity::CacheCluster { cache_cluster_id } => format!("cluster:{cache_cluster_id}"),
        CacheIdentity::CacheClusterNode {
            cache_cluster_id,
            cache_node_id,
        } => format!("cluster-node:{cache_cluster_id}:{cache_node_id}"),
        CacheIdentity::CacheClusterConfiguration { cache_cluster_id } => {
            format!("cluster-configuration:{cache_cluster_id}")
        }
        CacheIdentity::ReplicationGroupMember {
            replication_group_id,
            cache_cluster_id,
        } => format!("replication-group:{replication_group_id}:{cache_cluster_id}"),
        CacheIdentity::ServerlessCache { name } => format!("serverless-cache:{name}"),
        CacheIdentity::ServerlessCacheReader { name } => {
            format!("serverless-cache-reader:{name}")
        }
    }
}

/// The ONE reading of a credential this emulator holds for a cache: the SHA-256 of it,
/// hex-encoded.
///
/// A cache that authenticates a client has to be able to check what the client sent, and
/// an `AuthToken` or a user's password is never read back by any operation — so what is
/// kept is a one-way digest of it and not the secret: enough to answer an `AUTH`, and
/// nothing a reader of this emulator's state could use as a credential.
pub fn credential_digest(secret: &str) -> String {
    use ::sha2::Digest;
    let mut hasher = ::sha2::Sha256::new();
    hasher.update(secret.as_bytes());
    ::hex::encode(hasher.finalize())
}

/// What a session on a cache's socket is judged by, read off the store on every command.
#[derive(Debug, Clone, Default)]
pub struct CacheFacts {
    /// Whether the cache this socket was opened for is still there.
    pub exists: bool,
    /// The engine the cache runs, as `Engine` reports it.
    pub engine: String,
    /// The engine version, as `EngineVersion` / `FullEngineVersion` reports it: what a
    /// client reads as `redis_version`.
    pub engine_version: String,
    /// Whether a session on THIS socket may write: the primary's socket may, a replica's
    /// may not.
    pub writable: bool,
    /// Whether the cache is partitioned (cluster mode enabled).
    pub cluster_enabled: bool,
    /// The whole partition of a cluster mode enabled cache: one entry per shard, with the
    /// slots it serves and the address of each of its nodes. Empty for a cache whose
    /// keyspace is not partitioned, which has one keyspace and no map to publish.
    pub cluster_slots: Vec<slot_routing::ShardRouting>,
    /// The slots the shard THIS socket's node belongs to serves, which are the keys a
    /// command on it may name; `None` for a cache whose keyspace is not partitioned, where
    /// every key belongs to the one node.
    pub serving_slots: Option<(u16, u16)>,
    /// The member cluster this socket's node is, for the `CLUSTER` answers that state which
    /// node the session is on. Empty for a cache that is not a member of a group.
    pub node_cluster_id: String,
    /// The digests of the auth tokens that authenticate a client of this cache — more
    /// than one while a rotation has two live.
    pub auth_token_digests: Vec<String>,
    /// The user group whose users authenticate against this cache, when it has one.
    pub user_group_id: Option<String>,
    /// What the keyspace may grow to and how it makes room.
    pub limits: Limits,
    /// The `maxmemory-policy` the cache runs under, as a client reads it back.
    pub maxmemory_policy: String,
    /// How this cache's slow log is kept, as its `slowlog-log-slower-than` and
    /// `slowlog-max-len` parameters state it.
    pub slow_log: SlowLogPolicy,
    /// Where this node's slow log is delivered, when the cache carries an active slow-log
    /// `LogDeliveryConfiguration` whose destination is a CloudWatch Logs log group.
    pub slow_log_delivery: Option<SlowLogDelivery>,
}

/// Who a session is: the user it acts as, and what that user may do.
#[derive(Debug, Clone)]
pub struct SessionIdentity {
    pub user_name: String,
    pub rules: AccessRules,
}

/// The cache `identity` names, as it is NOW: the facts every command on its socket is
/// judged by.
///
/// Read out of the store on each command rather than captured when the socket was opened,
/// so a failover, a user-group change or a parameter change is in force on the sessions
/// already open.
pub fn cache_facts(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    identity: &CacheIdentity,
) -> CacheFacts {
    match identity {
        CacheIdentity::CacheCluster { cache_cluster_id }
        | CacheIdentity::CacheClusterConfiguration { cache_cluster_id }
        | CacheIdentity::CacheClusterNode {
            cache_cluster_id, ..
        } => {
            let Some(cluster) = store.cache_clusters.get(cache_cluster_id) else {
                return CacheFacts::default();
            };
            let (limits, policy) = cache_limits(
                store,
                &cluster.cache_parameter_group_name,
                cluster.cache_node_type.as_deref(),
            );
            CacheFacts {
                exists: true,
                engine: cluster.engine.clone(),
                // The RELEASE this node runs, resolved the one way every read of
                // an engine version resolves it ([`super::patch_release`]), so
                // what a client reads as `redis_version` is the version the
                // control plane publishes for this very cluster.
                engine_version: super::patch_release(&cluster.engine, &cluster.engine_version)
                    .to_string(),
                // A standalone cluster is the only node there is, so it is the writer.
                writable: true,
                cluster_enabled: false,
                // A standalone cluster's keyspace is not partitioned: it holds every key
                // and there is no map of shards to publish.
                cluster_slots: Vec::new(),
                serving_slots: None,
                node_cluster_id: cluster.cache_cluster_id.clone(),
                auth_token_digests: cluster.auth_token_digests.clone(),
                user_group_id: None,
                limits,
                maxmemory_policy: policy,
                slow_log: slow_log_policy(
                    store,
                    &cluster.cache_parameter_group_name,
                    cluster.cache_node_type.as_deref(),
                ),
                slow_log_delivery: slow_log_delivery(
                    cluster,
                    &cluster.log_delivery_configurations,
                ),
            }
        }
        CacheIdentity::ReplicationGroupMember {
            replication_group_id,
            cache_cluster_id,
        } => {
            let Some(group) = store.replication_groups.get(replication_group_id) else {
                return CacheFacts::default();
            };
            let member = store.cache_clusters.get(cache_cluster_id);
            let (limits, policy) = cache_limits(
                store,
                &group.cache_parameter_group_name,
                group
                    .cache_node_type
                    .as_deref()
                    .or_else(|| member.and_then(|cluster| cluster.cache_node_type.as_deref())),
            );
            CacheFacts {
                exists: member.is_some(),
                engine: group.engine.clone(),
                // The RELEASE this member runs, resolved as above: a group's
                // members run the group's engine version, and the cluster read
                // reports that same release for each of them.
                engine_version: super::patch_release(&group.engine, &group.engine_version)
                    .to_string(),
                // The regional primary of a global secondary also serves reads only.
                // Recheck the role per command so disassociation takes effect on open sessions.
                writable: group.is_shard_primary(cache_cluster_id)
                    && group.global_member_role.as_deref() != Some(super::GLOBAL_ROLE_SECONDARY),
                cluster_enabled: group.cluster_enabled,
                // The partition a cluster mode enabled group's keyspace is divided into,
                // and the slots THIS node's own shard serves — read off the group's shards
                // and its members' published endpoints, so a command for a key another
                // shard owns is answered with that shard's own address.
                cluster_slots: if group.cluster_enabled {
                    shard_routing(store, group)
                } else {
                    Vec::new()
                },
                serving_slots: group
                    .cluster_enabled
                    .then(|| serving_slots(group, cache_cluster_id))
                    .flatten(),
                node_cluster_id: cache_cluster_id.clone(),
                auth_token_digests: group.auth_token_digests.clone(),
                user_group_id: group.user_group_ids.first().cloned(),
                limits,
                maxmemory_policy: policy,
                slow_log: slow_log_policy(
                    store,
                    &group.cache_parameter_group_name,
                    group
                        .cache_node_type
                        .as_deref()
                        .or_else(|| member.and_then(|cluster| cluster.cache_node_type.as_deref())),
                ),
                // The log delivery of a group's MEMBER: the member's own record carries the
                // configurations the group was created or modified with, and the group's own
                // are what a member minted before a change not yet copied down reads.
                slow_log_delivery: member.and_then(|cluster| {
                    slow_log_delivery(
                        cluster,
                        if cluster.log_delivery_configurations.is_empty() {
                            &group.log_delivery_configurations
                        } else {
                            &cluster.log_delivery_configurations
                        },
                    )
                }),
            }
        }
        CacheIdentity::ServerlessCache { name }
        | CacheIdentity::ServerlessCacheReader { name } => {
            let Some(cache) = store.serverless_caches.get(name) else {
                return CacheFacts::default();
            };
            // A serverless cache runs no parameter group of its own — ElastiCache scales
            // and tunes it — so its keyspace is held to this emulator's own ceiling under
            // the engine's own default policy.
            let policy = SERVERLESS_MAXMEMORY_POLICY.to_string();
            CacheFacts {
                exists: true,
                engine: cache.engine.clone(),
                engine_version: cache.full_engine_version.clone(),
                // "You can't write against a read only replica": a session on the cache's
                // READER endpoint reads what the cache holds and writes nothing, which is
                // what makes that endpoint the read role's own.
                writable: !matches!(identity, CacheIdentity::ServerlessCacheReader { .. }),
                cluster_enabled: false,
                // A serverless cache is one cache with one keyspace: ElastiCache scales it
                // rather than partitioning it across shards a client routes between.
                cluster_slots: Vec::new(),
                serving_slots: None,
                node_cluster_id: String::new(),
                auth_token_digests: Vec::new(),
                user_group_id: cache.user_group_id.clone(),
                limits: Limits::of(keyspace::MAX_KEYSPACE_BYTES_U64, &policy),
                maxmemory_policy: policy,
                // No parameter group to read a threshold off, and a serverless cache carries
                // no `LogDeliveryConfigurations` at all, so its slow log is kept on the
                // engine's own defaults and delivered nowhere.
                slow_log: SlowLogPolicy::default(),
                slow_log_delivery: None,
            }
        }
    }
}

/// The `maxmemory-policy` a serverless cache's keyspace makes room by.
///
/// A serverless cache publishes no parameter group, so there is no caller-set policy to
/// read: the engine's own default is what it runs under.
pub const SERVERLESS_MAXMEMORY_POLICY: &str = "volatile-lru";

/// The whole partition of the cluster mode enabled group `group`: one entry per shard, in
/// the order the group holds its shards, with the address of each of its members.
///
/// Derived from the group's own shards and from each member cluster's published NODE endpoint
/// — the pair the control plane reports for that node (`CacheNode$Endpoint`) — so the map a
/// client builds from `CLUSTER SLOTS` names its nodes exactly as the control plane does, and a
/// member whose role or endpoint has changed is reported as it is NOW.
fn shard_routing(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group: &super::ReplicationGroupRecord,
) -> Vec<slot_routing::ShardRouting> {
    let shards = group.node_groups.len();
    group
        .node_groups
        .iter()
        .enumerate()
        .filter_map(|(index, shard)| {
            Some(slot_routing::ShardRouting {
                node_group_id: shard.node_group_id.clone(),
                slots: shard_slots(shard, index, shards)?,
                nodes: shard
                    .nodes_by_role()
                    .into_iter()
                    // A member this store holds no cluster record for has no endpoint to
                    // publish, so it is left out rather than named at an address nothing
                    // answers at: the map a client builds from `CLUSTER SLOTS` is the set of
                    // nodes it can really reach.
                    .filter_map(|(cache_cluster_id, primary)| {
                        let served = store.cache_clusters.get(&cache_cluster_id)?;
                        // The member's own node, which is the one a shard member holds: its
                        // endpoint is what the control plane publishes for it.
                        let node = served.nodes.first();
                        let host = node
                            .map(|node| node.endpoint_address.clone())
                            .filter(|host| !host.is_empty())
                            .unwrap_or_else(|| served.endpoint_address.clone());
                        let port = node.map_or(served.endpoint_port, |node| node.endpoint_port);
                        (!host.is_empty()).then_some(slot_routing::RoutedNode {
                            host,
                            port,
                            cache_cluster_id,
                            primary,
                        })
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The slots the shard the member cluster `cache_cluster_id` belongs to serves, or `None`
/// when no shard of `group` holds it.
fn serving_slots(
    group: &super::ReplicationGroupRecord,
    cache_cluster_id: &str,
) -> Option<(u16, u16)> {
    let shards = group.node_groups.len();
    group
        .node_groups
        .iter()
        .enumerate()
        .find(|(_, shard)| {
            shard
                .members
                .iter()
                .any(|member| member.cache_cluster_id == cache_cluster_id)
        })
        .and_then(|(index, shard)| shard_slots(shard, index, shards))
}

/// The first and last slot one shard serves: `NodeGroup$Slots` as the record carries it
/// ("the keyspace for this node group (shard)"), and the even division of the keyspace this
/// service gives a shard whose record carries none
/// ([`crate::state::default_slots`]).
fn shard_slots(
    shard: &super::NodeGroupRecord,
    index: usize,
    shards: usize,
) -> Option<(u16, u16)> {
    let written = shard.slots.clone().unwrap_or_else(|| {
        super::default_slots(
            i32::try_from(shards).unwrap_or(1),
            i32::try_from(index).unwrap_or(0),
        )
    });
    let (start, end) = super::slot_range(&written).ok()?;
    Some((u16::try_from(start).ok()?, u16::try_from(end).ok()?))
}

/// How the slow log of a cache running under the parameter group `group_name` on
/// `node_type` is kept: the `slowlog-log-slower-than` and `slowlog-max-len` values
/// `DescribeCacheParameters` reports for that group, so the engine's slow log is held to the
/// parameters the control plane published for it.
fn slow_log_policy(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group_name: &str,
    node_type: Option<&str>,
) -> SlowLogPolicy {
    SlowLogPolicy::of(
        parameter_value(store, group_name, node_type, slow_log::THRESHOLD_PARAMETER).as_deref(),
        parameter_value(store, group_name, node_type, slow_log::MAX_LENGTH_PARAMETER).as_deref(),
    )
}

/// Where the slow log of the node `cluster` is delivered, from the log-delivery
/// configurations `configurations` — `None` when none of them is a `slow-log` configuration
/// whose destination is a CloudWatch Logs log group, which is every cache that asked for no
/// slow-log delivery.
///
/// A configuration that settled in the ERROR state carries nowhere: it names a destination
/// that was not there when the configuration was resolved
/// ([`super::log_delivery::settle_log_delivery`]), and a delivery that is reported as having
/// failed must not start carrying records because the destination appeared later. Neither
/// does one a request has asked for no longer ([`super::LOG_DELIVERY_STATUS_DISABLING`]): a
/// client that turned its delivery off is answered by a stream that has stopped, and that
/// configuration is on its way out of the cache's list.
fn slow_log_delivery(
    cluster: &super::CacheClusterRecord,
    configurations: &[super::LogDeliveryRecord],
) -> Option<SlowLogDelivery> {
    let configured = configurations.iter().find(|record| {
        record
            .log_type
            .as_deref()
            .is_some_and(|log_type| log_type == slow_log::LOG_TYPE)
            && record
                .destination_type
                .as_deref()
                .is_some_and(|destination| destination == slow_log::CLOUDWATCH_LOGS_DESTINATION)
            && record.status != super::LOG_DELIVERY_STATUS_ERROR
            && !record.is_disabling()
    })?;
    let log_group = configured
        .destination_details
        .as_ref()?
        .cloud_watch_logs_details
        .as_ref()?
        .log_group
        .clone()
        .filter(|group| !group.is_empty())?;
    Some(SlowLogDelivery {
        log_group,
        log_format: configured.log_format.clone().unwrap_or_default(),
        cache_cluster_id: cluster.cache_cluster_id.clone(),
        // The node whose commands this socket serves: a cache this data plane serves is one
        // node, which is the first of the cluster's own nodes — and a cluster whose node
        // detail is not reported yet holds the one id such a cluster's node has.
        cache_node_id: cluster
            .nodes
            .first()
            .map(|node| node.cache_node_id.clone())
            .unwrap_or_else(|| super::FIRST_CACHE_NODE_ID.to_string()),
        region: cluster.region.clone(),
    })
}

/// What a cache running under the parameter group `group_name` on `node_type` may hold,
/// and the `maxmemory-policy` it makes room by — the values
/// `DescribeCacheParameters` reports for that group, so the data plane is held to the
/// parameters the control plane published for it.
fn cache_limits(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group_name: &str,
    node_type: Option<&str>,
) -> (Limits, String) {
    let policy = parameter_value(store, group_name, node_type, "maxmemory-policy")
        .unwrap_or_else(|| SERVERLESS_MAXMEMORY_POLICY.to_string());
    // A `maxmemory` the group does not publish, or one that is not a byte count, leaves
    // the cache on this emulator's own ceiling rather than on none; one that names MORE
    // than the ceiling is held to it. The ceiling is what keeps one keyspace from
    // consuming the host, so nothing a parameter says may take it away or raise it —
    // which is why it is clamped here as well as inside `Limits::of`.
    let max_bytes = parameter_value(store, group_name, node_type, "maxmemory")
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(keyspace::MAX_KEYSPACE_BYTES_U64, |named| {
            named.min(keyspace::MAX_KEYSPACE_BYTES_U64)
        });
    (Limits::of(max_bytes, &policy), policy)
}

/// The value the parameter `name` has for a cache running under the parameter group
/// `group_name` on `node_type`: what the group was given, else the engine's default for
/// the group's family, else the value that family publishes for this node type.
fn parameter_value(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group_name: &str,
    node_type: Option<&str>,
    name: &str,
) -> Option<String> {
    let group = store.parameter_group(group_name)?;
    if let Some(set) = group.parameter_values.get(name) {
        return Some(set.clone());
    }
    let parameter = store.family_parameter(&group.family, name)?;
    if let Some(value) = parameter.value.clone() {
        return Some(value);
    }
    let (memory_mib, vcpus) = super::parameters::node_type_capacity(node_type?)?;
    super::parameters::node_type_specific_value(name, memory_mib, vcpus)
}

/// The parameters a client reads back with `CONFIG GET`: the effective values of the
/// parameter group the cache runs under, `maxmemory` excepted — what this cache is really
/// held to is the clamped limit the session reports instead.
pub fn cache_parameters(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    identity: &CacheIdentity,
) -> Vec<(String, String)> {
    let (group_name, node_type) = match identity {
        CacheIdentity::CacheCluster { cache_cluster_id }
        | CacheIdentity::CacheClusterConfiguration { cache_cluster_id }
        | CacheIdentity::CacheClusterNode {
            cache_cluster_id, ..
        } => {
            let Some(cluster) = store.cache_clusters.get(cache_cluster_id) else {
                return Vec::new();
            };
            (
                cluster.cache_parameter_group_name.clone(),
                cluster.cache_node_type.clone(),
            )
        }
        CacheIdentity::ReplicationGroupMember {
            replication_group_id,
            ..
        } => {
            let Some(group) = store.replication_groups.get(replication_group_id) else {
                return Vec::new();
            };
            (
                group.cache_parameter_group_name.clone(),
                group.cache_node_type.clone(),
            )
        }
        // A serverless cache has no parameter group; the one setting a client can read is
        // the policy its keyspace makes room by.
        CacheIdentity::ServerlessCache { .. } | CacheIdentity::ServerlessCacheReader { .. } => {
            return vec![(
                "maxmemory-policy".to_string(),
                SERVERLESS_MAXMEMORY_POLICY.to_string(),
            )]
        }
    };
    let Some(group) = store.parameter_group(&group_name) else {
        return Vec::new();
    };
    let Some(defaults) = store.engine_defaults(&group.family) else {
        return Vec::new();
    };
    let capacity = node_type
        .as_deref()
        .and_then(super::parameters::node_type_capacity);
    defaults
        .values()
        .filter(|parameter| parameter.name != "maxmemory")
        .map(|parameter| {
            let value = group
                .parameter_values
                .get(&parameter.name)
                .cloned()
                .or_else(|| parameter.value.clone())
                .or_else(|| {
                    capacity.and_then(|(memory_mib, vcpus)| {
                        super::parameters::node_type_specific_value(
                            &parameter.name,
                            memory_mib,
                            vcpus,
                        )
                    })
                });
            (parameter.name.clone(), value.unwrap_or_default())
        })
        .collect()
}

/// Who a session that has NOT authenticated acts as, or `None` when the cache serves it
/// nothing until it does.
///
/// A cache with an auth token serves nothing before an `AUTH` with it. A cache with a user
/// group serves an unauthenticated session as the group's user named `default`, which is
/// what RBAC means — and only while that user is usable without a credential ("on" and
/// authenticating with no password), which is why a caller takes the engine's open access
/// away by giving the group a `default`-named user that is off or has a password. A cache
/// with neither serves every session the whole keyspace, as an open cache does.
pub fn default_identity(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    facts: &CacheFacts,
) -> Option<SessionIdentity> {
    if !facts.auth_token_digests.is_empty() {
        return None;
    }
    let Some(group_id) = facts.user_group_id.as_deref() else {
        return Some(SessionIdentity {
            user_name: super::DEFAULT_USER_NAME.to_string(),
            rules: AccessRules::unrestricted(),
        });
    };
    let user = group_member(store, group_id, super::DEFAULT_USER_NAME)?;
    let rules = AccessRules::parse(&user.access_string);
    let usable_without_a_credential = user.authentication.r#type
        == super::authentication_type::NO_PASSWORD
        || rules.no_password;
    (rules.enabled && usable_without_a_credential).then_some(SessionIdentity {
        user_name: user.user_name.clone(),
        rules,
    })
}

/// The user of this cache's user group that `user_name` names and `secret` authenticates,
/// or `None` when the pair authenticates nobody.
///
/// A user authenticates with one of the passwords it holds; a user that requires no
/// password authenticates with any; an `off` user authenticates with none, and neither
/// does a user of a group this cache does not serve — which is what makes removing a user
/// from the group take its access away. An IAM-authenticated user authenticates with an IAM
/// authentication token for itself, held to everything [`iam_authentication`] can establish
/// about one, which is why the account's own credential records are read here.
pub fn authenticate_cache_user(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    credentials: Option<&::engine::ServiceState<iam_authentication::AccountCredentials>>,
    facts: &CacheFacts,
    user_name: &str,
    secret: &str,
) -> Option<SessionIdentity> {
    let group_id = facts.user_group_id.as_deref()?;
    let user = group_member(store, group_id, user_name)?;
    let rules = AccessRules::parse(&user.access_string);
    if !rules.enabled {
        return None;
    }
    let digest = credential_digest(secret);
    // How the user authenticates decides what a credential has to be. A PASSWORD user is
    // authenticated by one of the passwords it holds, as the digest of it; a user that
    // requires no password is authenticated by any credential; and an IAM user is
    // authenticated by an IAM AUTHENTICATION TOKEN for itself
    // ([`iam_token_authenticates`]) — a credential that is not one of those three
    // authenticates nobody.
    let accepted = match user.authentication.r#type.as_str() {
        token if token == super::authentication_type::NO_PASSWORD => true,
        token if token == super::authentication_type::IAM => {
            iam_authentication::token_authenticates(secret, user, credentials, SystemTime::now())
        }
        _ => rules.no_password || user.authentication.password_digests.contains(&digest),
    };
    accepted.then_some(SessionIdentity {
        user_name: user.user_name.clone(),
        rules,
    })
}

/// The member of the user group `group_id` whose user NAME is `user_name`.
///
/// The membership is the group's own, so a user the group does not list is not a user of
/// the caches that group serves, however it authenticates.
fn group_member<'store>(
    store: &'store super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group_id: &str,
    user_name: &str,
) -> Option<&'store super::UserRecord> {
    let group = store.user_groups.get(group_id)?;
    group
        .user_ids
        .iter()
        .filter_map(|member| store.users.get(member))
        .find(|user| user.user_name == user_name)
}

/// Open the socket one cache is served on, and report the address it answers at —
/// `None` when this engine vends no listeners or the core could not bind, in which case
/// the caller publishes the name ElastiCache's own zone would carry instead.
///
/// `keyspace` is the data the socket serves: a member of a replication group is handed the
/// GROUP's keyspace, which is what makes a replica answer what the primary wrote, and
/// every other cache gets one of its own.
///
/// `tls` chooses the wire: a cache with in-transit encryption is served TLS-from-the-first
/// -byte, which is how a Valkey / Redis OSS client connects to one
/// (`engine.listeners().tcp`), and a cache without it is served in the clear
/// (`tcp_plaintext`). The core owns the socket, the bind interface, the port range, the
/// certificate and the connection caps in both cases.
///
/// The address the socket answers on is also recorded as one this emulator serves in
/// process (`service_common::dialable_data_planes`), so a client of this emulator that
/// cannot open a host socket — the code of a Lambda function attached to the cache's VPC —
/// opens its connection to the published address and is served by this same RESP server.
///
/// `in_vpc` says whether the cache was placed in a VPC of the account (a cache subnet group,
/// or — for a serverless cache — the subnets its VPC endpoint is deployed in). The NAMES the
/// control plane publishes for the nodes of such a cache are recorded as addresses it answers at
/// too ([`in_vpc_authorities`]), because a client inside that VPC dials the name it was handed;
/// and the placement is what decides whether the endpoint is published at an address of its OWN in
/// the loopback block the socket is dialable on, wherever a connection to such an address is
/// accepted there ([`publishes_an_address_of_its_own`]), rather than at the address the socket
/// itself answers on.
///
/// `wire` is the PROTOCOL the socket answers and the DATA it serves: the RESP server
/// [`resp_wire`] serves over a keyspace, and the Memcached text protocol [`memcached_wire`]
/// serves over one node's items. A member of a replication group is handed the GROUP's
/// keyspace, which is what makes a replica answer what the primary wrote, and every other
/// cache gets data of its own.
///
/// `engine_port` is the port the cache's ENGINE accepts connections on — the `Port` the create
/// configured, or the engine's own default where it named none — which is what every endpoint of
/// that cache PUBLISHES: `Endpoint$Port` is "the port number that the cache engine is listening
/// on", and the port a cache answers on is a property of the CACHE and not of the process serving
/// it, so it is the same figure on every endpoint of one cache and on every run. `None` for a cache
/// that publishes the port the core assigned its socket instead.
///
/// What the published pair is, therefore: that port at an ADDRESS this emulator answers the
/// endpoint at ([`published_endpoint_host`]). The pair the socket itself answers on stays this
/// emulator's own internal addressing — it is recorded here, beside the published pair and beside
/// the names the cache's VPC resolves for it, as an address this cache's plane answers at
/// ([`::service_common::dialable_data_planes`]), so a client inside the cache's VPC that dials the
/// published pair or resolves one of those names reaches this very cache.
pub async fn open_cache_data_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    identity: CacheIdentity,
    tls: bool,
    in_vpc: bool,
    engine_port: Option<i32>,
    wire: CacheWire,
) -> Option<CacheDataPlane> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let keyspace = match &wire {
        CacheWire::Resp(keyspace) => keyspace.clone(),
        CacheWire::Memcached(_) => None,
    }
    .unwrap_or_else(|| Arc::new(Mutex::new(Keyspace::default())));
    // The items the socket serves, for a socket serving the Memcached wire: held beside the
    // handle, so a SECOND socket of the same node's data can be opened over them.
    let mut memcached: Option<memcached_wire::SharedItems> = None;
    // ONE RESP server per cache, served at BOTH ends of its address: the socket the core
    // accepts a client's connections on, and the connections an IN-PROCESS client of this
    // emulator opens to the address the control plane publishes
    // (`service_common::dialable_data_planes`). A cache endpoint is reachable only from
    // inside the VPC it was placed in, so the client that reads it out of the control plane
    // and dials it is code this emulator itself runs — a function attached to that VPC —
    // and both ends are the same server over the same keyspace.
    let socket = resp_wire::CacheSocket {
        state: state.clone(),
        identity: identity.clone(),
        keyspace: Arc::clone(&keyspace),
        next_connection_id: Arc::new(AtomicU64::new(1)),
        // One slow log per SOCKET, which is one per node: it is the log of what this node
        // executed, whoever the session was and whichever keyspace it reached.
        slow_log: Arc::new(Mutex::new(SlowLog::default())),
        // And one script cache per socket, for the same reason: a script is loaded on the
        // NODE it was sent to ([`scripting`]).
        scripts: Arc::new(Mutex::new(scripting::ScriptCache::default())),
        // And one count of the scripts in execution per socket, for the same reason: a run
        // belongs to the node it was sent to, so a session asking this node whether anything
        // is running is answered about THIS node ([`scripting::SharedRunCount`]).
        running_scripts: scripting::run_count(),
        // The CloudWatch Logs store of this same engine, which is where a slow-log
        // `LogDeliveryConfiguration` naming a log group delivers. Read once, when the
        // socket is opened: the HANDLE is to the one shared store, so a group created later
        // is still the group a record lands in.
        logs: ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::service_state(engine),
        // The account's own network, where the security groups guarding this cache are read
        // on every connection ([`node_admission`]): a handle on the one shared store, so a
        // rule authorized or revoked later is the rule the next connection is judged by.
        network: node_admission::CacheNetwork::of(engine),
        // And the account's own credential records, where the credential an IAM authentication
        // token names is resolved ([`iam_authentication`]), read the same way: a key created
        // or deactivated later is the record the next `AUTH` is judged against.
        credentials: iam_authentication::account_credentials(engine),
    };
    let served = Arc::new(match &wire {
        CacheWire::Resp(_) => CacheServer::Resp(resp_wire::RespWire::new(socket.clone())),
        // ONE Memcached server per NODE, over the items that node alone holds: the nodes of a
        // Memcached cluster replicate nothing, so a key stored on one is held by that one.
        CacheWire::Memcached(items) => {
            let items = items.clone().unwrap_or_default();
            memcached = Some(Arc::clone(&items));
            CacheServer::Memcached(memcached_wire::MemcachedWire::new(
                memcached_wire::MemcachedSocket {
                    state: state.clone(),
                    identity: identity.clone(),
                    items,
                    gate: socket.gate(),
                },
            ))
        }
    });
    // The handshake an in-process connection meets at byte 0: a cache with in-transit
    // encryption is terminated by the CORE on its socket, so the core's own server runs the
    // handshake on the pipe too; a cache served in the clear negotiates nothing.
    let upgrader = if tls { listeners.tls_upgrader().ok() } else { None };
    // A cache whose TLS the core could not prepare at all is served on its SOCKET only: a
    // plaintext plane recorded for an address a client opens a handshake on would answer
    // that handshake with RESP bytes instead of failing cleanly, which is the one thing a
    // published address must never do.
    let in_process = !tls || upgrader.is_some();
    let handler = ::service_common::dialable_data_planes::SharedHandler(Arc::clone(&served));
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one
    // built with no IO driver, which is what a host driving this emulator in process may
    // hand a request — leaves this create without an address of its own instead of taking
    // the request down with it.
    let opened = ::tokio::spawn(async move {
        match tls {
            true => listeners.tcp(handler).await.ok(),
            false => listeners.tcp_plaintext(handler).await.ok(),
        }
    })
    .await;
    let listener = opened.ok().flatten()?;
    // The address the CORE says the listener is dialable at, read through the one shared
    // reading of it: a wildcard bind has no single address to dial and is published as
    // loopback, and an IPv6 bind keeps its brackets.
    let authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
    let port = ::service_common::data_plane_addressing::addressed_port(Some(&authority))
        .unwrap_or_else(|| i32::from(listener.port()));
    // WHAT the control plane publishes: the port this cache's ENGINE accepts connections on, at an
    // address this emulator answers this endpoint at ([`published_endpoint_host`]) — and the pair
    // the socket itself answers on for a cache that publishes no port of its own.
    //
    // Both the socket's own pair and the published one are recorded below as addresses this one
    // server answers at, so a client reaching either is reaching this cache.
    let endpoint = ServedEndpoint {
        host: published_endpoint_host(&host, port, engine_port, in_vpc, listener.addr().ip()),
        port: engine_port.unwrap_or(port),
    };
    // The published pair is now recorded as one this emulator SERVES, so an in-process client
    // dialling it reaches this cache's own RESP server instead of being answered as a client of an
    // address nothing listens at. The record goes with the handle, exactly as the port goes with
    // the listener.
    let published_authority = (endpoint.host != host || endpoint.port != port)
        .then(|| u16::try_from(endpoint.port).ok())
        .flatten()
        .map(|port| {
            ::service_common::data_plane_addressing::host_port_authority(&endpoint.host, port)
        });
    let authorities: Vec<String> = [Some(authority), published_authority]
        .into_iter()
        .flatten()
        .chain(in_vpc_authorities(state, &identity, endpoint.port))
        .collect();
    let dialable = in_process
        .then(|| ::service_common::dialable_data_planes::DialablePlanes::of(engine))
        .flatten()
        .map(|planes| {
            let plane = ::service_common::dialable_data_planes::served_in_process(served, upgrader);
            // WHO may open a connection to this cache is its own security groups' to say, and a
            // connection no inbound rule of them admits is never ESTABLISHED: the gate sits in
            // front of the plane, so such a client's connection attempt fails with nothing
            // served ([`admitted_plane`]).
            let plane = admitted_plane::admitting(plane, socket.gate());
            planes.opening(authorities, SIGNING_NAME, &plane)
        });
    Some(CacheDataPlane {
        endpoint,
        keyspace,
        items: memcached,
        _listener: listener,
        _dialable: dialable,
    })
}

/// The addresses ONE node of a cache placed in a VPC of the account answers at BESIDE the pair
/// its own socket does: the DNS names that VPC's resolver answers for it, each at this node's own
/// port ([`super::vpc_cache_node_names::member_authorities`] for a member of a replication group,
/// [`super::vpc_cache_node_names::cluster_authorities`] for a standalone cluster) — and the
/// ADDRESS the node's own interface holds inside that VPC, which is what those names resolve to
/// there ([`super::vpc_cache_node_names::node_address_authorities`]).
///
/// Those names are what the control plane PUBLISHES for such a cache
/// ([`super::CacheClusterRecord::node_endpoint_address`]), and a client inside the cache's VPC —
/// the only vantage point they are reachable from — either dials the name it was handed or
/// RESOLVES it first and dials the address that VPC answered with. Both lead to this node: each
/// is recorded here as an address this node's own plane answers at
/// ([`::service_common::dialable_data_planes`], the register such a client opens its connection
/// through), so the endpoint the control plane published is one a connection is ACCEPTED at
/// however the client reached it.
///
/// Empty for a cache in no VPC of the account, which has no name of that VPC's to answer.
fn in_vpc_authorities(
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    identity: &CacheIdentity,
    port: i32,
) -> Vec<String> {
    let store = state.lock();
    let named = match identity {
        CacheIdentity::ReplicationGroupMember {
            replication_group_id,
            cache_cluster_id,
        } => super::vpc_cache_node_names::member_authorities(
            &store,
            replication_group_id,
            cache_cluster_id,
            port,
        ),
        CacheIdentity::CacheCluster { cache_cluster_id } => {
            super::vpc_cache_node_names::cluster_authorities(&store, cache_cluster_id, port)
        }
        CacheIdentity::CacheClusterNode {
            cache_cluster_id,
            cache_node_id,
        } => super::vpc_cache_node_names::cluster_node_authorities(
            &store,
            cache_cluster_id,
            cache_node_id,
            port,
        ),
        CacheIdentity::CacheClusterConfiguration { cache_cluster_id } => {
            super::vpc_cache_node_names::cluster_configuration_authorities(
                &store,
                cache_cluster_id,
                port,
            )
        }
        _ => Vec::new(),
    };
    named
        .into_iter()
        .chain(super::vpc_cache_node_names::node_address_authorities(
            &store, identity, port,
        ))
        .collect()
}

/// The cluster the Memcached node `identity` names belongs to, as it is NOW: the facts every
/// command on that node's socket is judged by ([`memcached_wire`]).
///
/// Read out of the store on each command rather than captured when the socket was opened, so
/// a node added to the cluster, one taken out of it, a parameter changed or the cluster's
/// deletion is what the next command is answered against.
pub fn memcached_facts(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    identity: &CacheIdentity,
) -> memcached_wire::MemcachedFacts {
    let (CacheIdentity::CacheCluster { cache_cluster_id }
    | CacheIdentity::CacheClusterConfiguration { cache_cluster_id }
    | CacheIdentity::CacheClusterNode {
        cache_cluster_id, ..
    }) = identity
    else {
        return memcached_wire::MemcachedFacts::default();
    };
    let Some(cluster) = store.cache_clusters.get(cache_cluster_id) else {
        return memcached_wire::MemcachedFacts::default();
    };
    // The names the account's VPC resolves for this cluster's nodes are what a client INSIDE
    // that VPC was handed; a cluster in no VPC of the account has no such name, and the host
    // it reports for a node is the address that node is published at.
    let named_in_vpc = cluster.cache_subnet_group_name.is_some();
    memcached_wire::MemcachedFacts {
        exists: true,
        engine_version: super::patch_release(&cluster.engine, &cluster.engine_version).to_string(),
        limits: Some(memcached_limits(
            store,
            &cluster.cache_parameter_group_name,
            cluster.cache_node_type.as_deref(),
        )),
        nodes: cluster
            .nodes
            .iter()
            .map(|node| memcached_wire::MemcachedNode {
                host: match named_in_vpc {
                    true => super::vpc_cache_node_names::cluster_node_host(
                        cluster,
                        &node.cache_node_id,
                    ),
                    false => node.endpoint_address.clone(),
                },
                // The ADDRESS beside that host: the one the node's own interface holds inside
                // the cluster's VPC, which is what the host resolves to there
                // ([`super::CacheNodeRecord::private_address`]) — and, for a cluster in no VPC
                // of the account, the address its endpoint is published at, which is the only
                // address such a node has.
                address: node
                    .private_address
                    .clone()
                    .unwrap_or_else(|| node.endpoint_address.clone()),
                port: node.endpoint_port,
            })
            .collect(),
        config_version: cluster.config_version,
    }
}

/// What ONE node of a Memcached cluster running under the parameter group `group_name` on
/// `node_type` may hold: the values `DescribeCacheParameters` reports for that group, so the
/// data plane is held to the parameters the control plane published for it.
///
/// `max_item_size` is "the size, in bytes, of the largest item that can be stored in the
/// cache" and `max_cache_memory` the node type's own capacity in mebibytes. Both are held to
/// this emulator's own ceilings ([`keyspace::MAX_KEYSPACE_BYTES`],
/// [`keyspace::MAX_VALUE_BYTES`]), which is what keeps one cache from exhausting the host —
/// so a parameter value is honoured only as far as it is under them, and a group that
/// publishes neither leaves the node on the ceilings themselves.
fn memcached_limits(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    group_name: &str,
    node_type: Option<&str>,
) -> memcached_items::ItemLimits {
    let max_item_bytes = parameter_value(store, group_name, node_type, "max_item_size")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(keyspace::MAX_VALUE_BYTES)
        .min(keyspace::MAX_VALUE_BYTES);
    let max_bytes = parameter_value(store, group_name, node_type, "max_cache_memory")
        .and_then(|value| value.parse::<usize>().ok())
        .and_then(|mebibytes| mebibytes.checked_mul(1024 * 1024))
        .unwrap_or(keyspace::MAX_KEYSPACE_BYTES)
        .min(keyspace::MAX_KEYSPACE_BYTES);
    memcached_items::ItemLimits {
        max_item_bytes: max_item_bytes.min(max_bytes),
        max_bytes,
    }
}

/// The ADDRESS half of what ONE endpoint publishes, for a socket the core bound on `host` and
/// assigned `socket_port`, serving a cache that publishes `engine_port` (`None` for one that
/// publishes the socket's own port) and sits `in_vpc` under a bind that took `bound`.
///
/// An endpoint of the account is an endpoint of its OWN, so the pair published has to tell it
/// apart from every sibling — the nodes of one cache and the caches of one account alike:
///
/// * a cache whose endpoints carry the port its ENGINE accepts connections on carries that one
///   port on every one of them, so the ADDRESS is what tells them apart: each is published at
///   its own address in the loopback block ([`own_node_address`], derived from its own socket's
///   port), which is also where the names the cache's VPC resolves for it point;
/// * a cache that publishes the port the core assigned its socket is already told apart by that
///   port, so it keeps the address the core says the socket is dialable at — and, where the bind
///   took every local address of the interface, the endpoint's own address in the loopback block
///   for a cache placed in a VPC, which accepts a connection there too
///   ([`publishes_an_address_of_its_own`]).
///
/// Either way the published pair is recorded as an address this cache's own plane answers at
/// ([`open_cache_data_plane`]), so a client inside the cache's VPC — the vantage point such an
/// endpoint is reachable from, as on AWS — reaches this cache by dialling exactly what it was
/// handed.
fn published_endpoint_host(
    host: &str,
    socket_port: i32,
    engine_port: Option<i32>,
    in_vpc: bool,
    bound: ::std::net::IpAddr,
) -> String {
    let endpoint_of_its_own =
        engine_port.is_some() || (in_vpc && publishes_an_address_of_its_own(bound));
    endpoint_of_its_own
        .then(|| own_node_address(host, socket_port))
        .flatten()
        .filter(|address| *address != host)
        .unwrap_or_else(|| host.to_string())
}

/// ONE endpoint's own address in the IPv4 loopback block the core bound its socket on, which is
/// unique to it because it is derived from the port the core assigned that socket.
///
/// Each NODE of a cache is reached at an endpoint of its own — on AWS the address of the
/// interface that node holds in the VPC, so the N nodes of a cache resolve to N different
/// backends — and this is the address this emulator has to give one.
///
/// This emulator's listeners are all bound on the one interface the operator chose, so an
/// endpoint cannot be given a socket of its own on an address of its own; what it can be given is
/// its own address out of the `127.0.0.0/8` block RFC 1122 reserves for host loopback, derived
/// from its own socket's port so that it is unique per endpoint and the same on every read.
///
/// This endpoint's own plane is recorded as answering at the pair that address completes
/// ([`open_cache_data_plane`] records the server under the pair the control plane publishes as
/// well as under the socket's own), which is how the code this emulator runs inside the cache's
/// VPC opens a connection to it.
///
/// `host` is the address that socket is dialable at: `None` for one outside the IPv4 loopback
/// block — a routable bind, or an IPv6 one — where this emulator has no second address of that
/// same interface and family to give an endpoint.
fn own_node_address(host: &str, port: i32) -> Option<String> {
    let dialable: ::std::net::IpAddr = host.trim_matches(['[', ']']).parse().ok()?;
    if !matches!(dialable, ::std::net::IpAddr::V4(address) if address.is_loopback()) {
        return None;
    }
    let port = u16::try_from(port).ok()?;
    Some(format!("127.0.{}.{}", port >> 8, port & 0xff))
}

/// Whether ONE endpoint of a cache placed in a VPC of the account that carries its SOCKET's port
/// is published at an address of its OWN ([`own_node_address`]) rather than at the address its
/// socket answers on.
///
/// A socket bound on ONE address of an interface accepts a connection at that address and at no
/// other. So under the one-address bind the core makes by default, and under any single address an
/// operator names, such an endpoint carries the address its socket answers on — told apart from its
/// siblings by the port the core assigned it. Where the bind takes every local address of the
/// interface (`bound` unspecified) every address of the loopback block accepts a connection there,
/// so the endpoint's own is published and a socket of the host reaches it too.
///
/// An endpoint carrying the port its cache's ENGINE accepts connections on is published at an
/// address of its own whatever the bind ([`published_endpoint_host`]), because the port no longer
/// tells one endpoint of a cache from another.
fn publishes_an_address_of_its_own(bound: ::std::net::IpAddr) -> bool {
    bound.is_unspecified()
}

/// Whether this emulator serves a data plane for a cache running `engine`.
///
/// Valkey and Redis OSS speak RESP, which is the wire [`resp_wire`] serves. Memcached speaks
/// its own text protocol, which [`memcached_wire`] serves — so a Memcached cache gets a
/// socket of its own too, one per NODE, and what answers there is the wire its clients speak.
pub fn engine_speaks_resp(engine: &str) -> bool {
    matches!(
        engine.to_ascii_lowercase().as_str(),
        super::DEFAULT_ENGINE | super::ENGINE_VALKEY
    )
}

/// Whether a cache running `engine` speaks the Memcached text protocol, which is the other
/// wire this emulator serves ([`memcached_wire`]).
pub fn engine_speaks_memcached(engine: &str) -> bool {
    engine.to_ascii_lowercase() == super::ENGINE_MEMCACHED
}

/// Which WIRE a cache running `engine` is served, as the name of its protocol: `None` for an
/// engine this emulator has no server for at all, which is a cache it opens no socket for.
pub fn engine_protocol(engine: &str) -> Option<CacheProtocol> {
    if engine_speaks_resp(engine) {
        return Some(CacheProtocol::Resp);
    }
    engine_speaks_memcached(engine).then_some(CacheProtocol::Memcached)
}

/// The protocol a cache's socket answers, without the data that socket serves: what
/// [`engine_protocol`] reads off a cache's engine, and what decides which [`CacheWire`] its
/// sockets are opened with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheProtocol {
    /// See [`CacheWire::Resp`].
    Resp,
    /// See [`CacheWire::Memcached`].
    Memcached,
}

/// Open the socket a STANDALONE cache cluster is served on and publish its address on the
/// cluster's record, so the endpoint `DescribeCacheClusters` reports is one a client can
/// reach.
///
/// A cluster whose clients speak RESP is ONE node on one socket. A MEMCACHED cluster is as
/// many nodes as it holds, each on a socket of its own over its own items, because the nodes
/// of such a cluster replicate nothing — and its configuration endpoint, "a Memcached cluster
/// endpoint which can be used by an application to connect to any node in the cluster", is
/// published at the address of the first of them, which is what a client dialling it reaches.
///
/// Called by the create once the record is stored, and by every operation that changes which
/// nodes a cluster holds, so a node added later is served too. A node that already has a
/// socket keeps it. Does nothing on an engine that vends no listeners, or for a cache engine
/// this emulator serves no wire for — in which case the cluster keeps an address of this
/// emulator's own that no socket answers at.
pub async fn serve_cache_cluster<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    cache_cluster_id: &str,
) {
    serve_cache_cluster_holding(engine, state, cache_cluster_id, None).await
}

/// [`serve_cache_cluster`] for a cluster that keeps a data set it already had:
/// `keyspace` is the data the new socket serves, and `None` starts it empty.
///
/// The one caller that hands a keyspace in is the delete that RETAINS a
/// replication group's primary cluster: the group's socket closes with the group,
/// and the cluster that stays behind keeps what it held, because retaining the
/// primary is what keeps a group's data.
pub async fn serve_cache_cluster_holding<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    cache_cluster_id: &str,
    keyspace: Option<SharedKeyspace>,
) {
    let identity = CacheIdentity::CacheCluster {
        cache_cluster_id: cache_cluster_id.to_string(),
    };
    let (protocol, tls, in_vpc, engine_port) = {
        let store = state.lock();
        let Some(cluster) = store.cache_clusters.get(cache_cluster_id) else {
            return;
        };
        let Some(protocol) = engine_protocol(&cluster.engine) else {
            return;
        };
        (
            protocol,
            cluster.transit_encryption_enabled.unwrap_or(false),
            cluster.cache_subnet_group_name.is_some(),
            cluster.endpoint_port,
        )
    };
    if protocol == CacheProtocol::Memcached {
        serve_memcached_nodes(engine, state, cache_cluster_id, tls, in_vpc, engine_port).await;
        return;
    }
    if state.lock().cache_data_planes.get(&identity).is_some() {
        return;
    }
    // The cluster's endpoints carry the port its engine accepts connections on, at the address this
    // emulator answers the cluster at ([`open_cache_data_plane`], which records the plane under that
    // pair). Its names inside the account's VPC are recorded as addresses this same plane answers at
    // ([`in_vpc_authorities`]), for the client there that resolved one.
    let Some(plane) = open_cache_data_plane(
        engine,
        state,
        identity.clone(),
        tls,
        in_vpc,
        Some(engine_port),
        CacheWire::Resp(keyspace),
    )
    .await
    else {
        return;
    };
    let mut store = state.lock();
    if let Some(cluster) = store.cache_clusters.get_mut(cache_cluster_id) {
        cluster.publish_served_endpoint(plane.endpoint());
    }
    store.cache_data_planes.insert(&identity, plane);
}

/// Open the socket EVERY node of a Memcached cluster is served on — one per node, over the
/// items that node alone holds — and publish each node's own address on its record, beside the
/// socket the cluster's CONFIGURATION endpoint is served on.
///
/// The nodes of a Memcached cluster replicate nothing: each is its own server with its own
/// data, which is why each gets a socket and an address of its own, and why a key stored on
/// one is answered by that one alone. The cluster's configuration endpoint is "a Memcached
/// cluster endpoint which can be used by an application to connect to any node in the
/// cluster", so it is an endpoint of the CLUSTER: it is given an address of its own — no
/// endpoint of the account shares one — and what answers there is one of the cluster's nodes,
/// over that node's own items, which is what AWS's own configuration endpoint resolves to. A
/// client dialling it reaches a node of this cluster and reads the whole node list off it with
/// the auto-discovery command ([`memcached_wire`]).
///
/// A node that already has a socket keeps it, so a cluster that has grown is served by
/// opening sockets for the nodes it gained.
async fn serve_memcached_nodes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    cache_cluster_id: &str,
    tls: bool,
    in_vpc: bool,
    engine_port: i32,
) {
    let node_ids: Vec<String> = {
        let store = state.lock();
        let Some(cluster) = store.cache_clusters.get(cache_cluster_id) else {
            return;
        };
        cluster.node_ids()
    };
    for cache_node_id in node_ids {
        let identity = CacheIdentity::CacheClusterNode {
            cache_cluster_id: cache_cluster_id.to_string(),
            cache_node_id: cache_node_id.clone(),
        };
        if state.lock().cache_data_planes.get(&identity).is_some() {
            continue;
        }
        let Some(plane) = open_cache_data_plane(
            engine,
            state,
            identity.clone(),
            tls,
            in_vpc,
            Some(engine_port),
            CacheWire::Memcached(None),
        )
        .await
        else {
            return;
        };
        let mut store = state.lock();
        if let Some(cluster) = store.cache_clusters.get_mut(cache_cluster_id) {
            cluster.publish_served_node_endpoint(&cache_node_id, plane.endpoint());
        }
        store.cache_data_planes.insert(&identity, plane);
    }
    serve_memcached_configuration_endpoint(engine, state, cache_cluster_id, tls, in_vpc, engine_port)
        .await;
}

/// Open the socket a Memcached cluster's CONFIGURATION endpoint is served on, over the items
/// of the node it is published at, and publish its address as the cluster's
/// `ConfigurationEndpoint`; see [`serve_memcached_nodes`].
async fn serve_memcached_configuration_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    cache_cluster_id: &str,
    tls: bool,
    in_vpc: bool,
    engine_port: i32,
) {
    let identity = CacheIdentity::CacheClusterConfiguration {
        cache_cluster_id: cache_cluster_id.to_string(),
    };
    // The node the configuration endpoint answers out of: the first of the cluster's own, so
    // the endpoint leads to a node that really holds items rather than to a store no node has.
    let items = {
        let store = state.lock();
        if store.cache_data_planes.get(&identity).is_some() {
            return;
        }
        let Some(cache_node_id) = store
            .cache_clusters
            .get(cache_cluster_id)
            .and_then(|cluster| cluster.nodes.first())
            .map(|node| node.cache_node_id.clone())
        else {
            return;
        };
        store
            .cache_data_planes
            .get(&CacheIdentity::CacheClusterNode {
                cache_cluster_id: cache_cluster_id.to_string(),
                cache_node_id,
            })
            .and_then(|plane| plane.items().cloned())
    };
    let Some(items) = items else {
        return;
    };
    let Some(plane) = open_cache_data_plane(
        engine,
        state,
        identity.clone(),
        tls,
        in_vpc,
        Some(engine_port),
        CacheWire::Memcached(Some(items)),
    )
    .await
    else {
        return;
    };
    let mut store = state.lock();
    if let Some(cluster) = store.cache_clusters.get_mut(cache_cluster_id) {
        cluster.publish_served_configuration_endpoint(plane.endpoint());
    }
    store.cache_data_planes.insert(&identity, plane);
}

/// Open the socket EVERY member of a replication group is served on, over the ONE keyspace
/// the group holds, and publish each member's address on its own record — so the group's
/// primary and reader endpoints, and every member cluster's node endpoint, are addresses a
/// client can reach.
///
/// Called by the create and by every operation that adds a member to a group (a replica
/// added, a shard added), so a member minted later is served as the ones created with the
/// group are. A member that already has a socket keeps it.
pub async fn serve_replication_group<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    replication_group_id: &str,
) {
    serve_replication_group_holding(engine, state, replication_group_id, None).await
}

/// [`serve_replication_group`] for a group that starts from a data set it was given:
/// `restored` is what the group's keyspace holds before any client writes to it, and `None`
/// starts it empty.
///
/// The one caller that hands a keyspace in is a create that RESTORES the group from a
/// snapshot: the group's members all read and write that one keyspace, so the data the
/// snapshot captured is what a client's first read at the group's primary endpoint answers.
pub async fn serve_replication_group_holding<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    replication_group_id: &str,
    restored: Option<SharedKeyspace>,
) {
    serve_group_members(engine, state, replication_group_id, restored).await;
    // And the NAMES the group's two roles answer at, for a group placed in a VPC of the account:
    // each of them routed to the member holding that role, which is what a failover moves
    // ([`role_routing`]).
    role_routing::publish_role_planes(engine, state, replication_group_id);
}

/// Open the socket every member of the group that has none is served on, which
/// [`serve_replication_group_holding`] does before it publishes the names the group's roles
/// answer at.
async fn serve_group_members<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    replication_group_id: &str,
    restored: Option<SharedKeyspace>,
) {
    // One pass per member, and never more: the loop below takes the next member that has
    // no socket, and a member it could not open one for ends it — so it runs at most as
    // many times as the group has members, which the group's own quota bounds.
    loop {
        let (identity, keyspace, tls, in_vpc, engine_port) = {
            let store = state.lock();
            let Some(group) = store.replication_groups.get(replication_group_id) else {
                return;
            };
            if !engine_speaks_resp(&group.engine) {
                return;
            }
            let shards = group.node_groups.len();
            // The next member that has no socket, and the SHARD it belongs to.
            let next = group
                .node_groups
                .iter()
                .enumerate()
                .flat_map(|(index, shard)| {
                    shard.members.iter().map(move |member| {
                        (
                            index,
                            shard,
                            CacheIdentity::ReplicationGroupMember {
                                replication_group_id: replication_group_id.to_string(),
                                cache_cluster_id: member.cache_cluster_id.clone(),
                            },
                        )
                    })
                })
                .find(|(_, _, identity)| store.cache_data_planes.get(identity).is_none());
            let Some((index, shard, identity)) = next else {
                return;
            };
            // The keyspace this member reads and writes: the one already open for a member
            // of ITS OWN SHARD, which is what makes a replica answer what its primary
            // wrote — and what keeps the shards of a partitioned group the separate
            // keyspaces the partition is. A group whose keyspace is not partitioned has one
            // shard, so its members all share the one keyspace.
            let held = shard
                .members
                .iter()
                .map(|member| CacheIdentity::ReplicationGroupMember {
                    replication_group_id: replication_group_id.to_string(),
                    cache_cluster_id: member.cache_cluster_id.clone(),
                })
                .find_map(|identity| store.cache_data_planes.get(&identity))
                .map(|plane| Arc::clone(plane.keyspace()));
            // The FIRST member of a shard takes the data set this call was given, so a
            // restored group is served what its snapshot captured — narrowed to the slots
            // this shard serves, because a key belongs to the shard its slot belongs to and
            // to no other.
            let keyspace = held.or_else(|| {
                let restored = restored.as_ref()?;
                let Some(slots) = group
                    .cluster_enabled
                    .then(|| shard_slots(shard, index, shards))
                    .flatten()
                else {
                    return Some(Arc::clone(restored));
                };
                let held = Keyspace::holding_only(&lock_keyspace(restored), |key| {
                    let slot = slot_routing::key_slot(key);
                    slot >= slots.0 && slot <= slots.1
                });
                Some(Arc::new(Mutex::new(held)))
            });
            (
                identity,
                keyspace,
                group.transit_encryption_enabled,
                group.cache_subnet_group_name.is_some(),
                group.port,
            )
        };
        let CacheIdentity::ReplicationGroupMember {
            ref cache_cluster_id,
            ..
        } = identity
        else {
            return;
        };
        let member_id = cache_cluster_id.clone();
        let Some(plane) = open_cache_data_plane(
            engine,
            state,
            identity.clone(),
            tls,
            in_vpc,
            // Every endpoint of a group carries the port the group's members accept connections
            // on (`CreateReplicationGroup$Port`, "the port number on which each member of the
            // replication group accepts connections"), which is each member cluster's own.
            Some(engine_port),
            CacheWire::Resp(keyspace),
        )
        .await
        else {
            return;
        };
        let mut store = state.lock();
        if let Some(cluster) = store.cache_clusters.get_mut(&member_id) {
            cluster.publish_served_endpoint(plane.endpoint());
        }
        store.cache_data_planes.insert(&identity, plane);
    }
}

/// Open the sockets a serverless cache is served on and publish their addresses as the
/// cache's `Endpoint` and `ReaderEndpoint`.
///
/// A serverless cache publishes TWO endpoints — the one a client writes to and the one it
/// reads from — so it is served by TWO sockets over the ONE keyspace: a session on the
/// reader's socket reads what the cache holds and writes nothing (the engine's own
/// `-READONLY`), which is what makes the reader endpoint the read role's own endpoint
/// rather than a second name for the writer's.
///
/// WHAT each endpoint publishes is the pair the socket serving that role ANSWERS at
/// ([`open_cache_data_plane`]): a published endpoint is an address a connection to the cache is
/// accepted at, dialled exactly as it was published, so it carries the host the core says that
/// socket is dialable at and the port the core assigned it. The core owns the port range, so no
/// socket of this emulator listens on the port an ElastiCache serverless cache's engine answers
/// on, and a pair naming that port would be a pair nothing accepts a connection at — the one
/// thing a published endpoint must never be. That engine port stays what it is a property of the
/// ENGINE for: the port a client's SECURITY GROUP rule guarding the role names, read as such on
/// every connection ([`node_admission`]), and the port published beside the name ElastiCache's
/// own DNS zone would give a cache this emulator serves no wire for
/// ([`super::serverless_endpoint_ports`]). Two sockets mean two pairs, so the two roles of one
/// cache and the caches of one account are each reached at an endpoint of their own.
///
/// Both are always served TLS, because that is the only way ElastiCache serves a
/// serverless cache. The core owns the socket, the bind interface, the port range, the
/// certificate and the connection caps for each of them ([`open_cache_data_plane`]), and
/// the two are bounded by what bounds the caches themselves: this account holds at most
/// [`super::SERVERLESS_CACHE_QUOTA`] serverless caches, so the sockets a request can make
/// this process open are bounded by that quota and not by the request.
///
/// `restored` is the data set the cache starts with: the keyspace a snapshot the create
/// named was taken of, so a client's first `GET` on a restored cache answers what was
/// stored before the snapshot. `None` for a cache created from nothing, which starts empty.
///
/// Idempotent, and it RE-publishes: a cache whose sockets are already open keeps them and
/// has their addresses written onto its record again, so a `ModifyServerlessCache` that
/// moved the cache onto another engine publishes the pair the cache answers on instead of
/// leaving behind an address nothing listens at.
pub async fn serve_serverless_cache<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsElasticacheAmazonelasticachev9State>,
    name: &str,
    restored: Option<SharedKeyspace>,
) {
    let writer = CacheIdentity::ServerlessCache {
        name: name.to_string(),
    };
    let reader = CacheIdentity::ServerlessCacheReader {
        name: name.to_string(),
    };
    // What the two sockets serve, read under one guard taken and dropped before the awaits
    // below: the keyspace the cache ALREADY holds when one of its sockets is open, so a
    // second call neither moves a client's data nor opens a second keyspace beside it.
    let (serves_resp, held) = {
        let store = state.lock();
        let Some(cache) = store.serverless_caches.get(name) else {
            return;
        };
        (
            engine_speaks_resp(&cache.engine),
            store
                .cache_data_planes
                .get(&writer)
                .map(|plane| Arc::clone(plane.keyspace())),
        )
    };
    if !serves_resp {
        return;
    }
    // The WRITER's socket first: its keyspace is the one the reader's socket shares, which
    // is what makes a read on the reader endpoint answer what was written on the writer's.
    let keyspace = match held {
        Some(keyspace) => keyspace,
        None => {
            // Each endpoint keeps the pair its own socket answers on
            // ([`open_cache_data_plane`]).
            let Some(plane) = open_cache_data_plane(
                engine,
                state,
                writer.clone(),
                true,
                true,
                None,
                CacheWire::Resp(restored),
            )
            .await
            else {
                return;
            };
            let keyspace = Arc::clone(plane.keyspace());
            state.lock().cache_data_planes.insert(&writer, plane);
            keyspace
        }
    };
    if state.lock().cache_data_planes.get(&reader).is_none() {
        let Some(plane) = open_cache_data_plane(
            engine,
            state,
            reader.clone(),
            true,
            true,
            None,
            CacheWire::Resp(Some(keyspace)),
        )
        .await
        else {
            return;
        };
        state.lock().cache_data_planes.insert(&reader, plane);
    }
    // Published once both sockets are open, so neither endpoint ever names a port that is
    // not yet accepting connections.
    let mut store = state.lock();
    let served = [&writer, &reader].map(|identity| {
        store
            .cache_data_planes
            .get(identity)
            .map(|plane| plane.endpoint().clone())
    });
    let [writer_endpoint, reader_endpoint] = served;
    if let Some(cache) = store.serverless_caches.get_mut(name) {
        if let Some(endpoint) = writer_endpoint {
            cache.endpoint_address = endpoint.host;
            cache.endpoint_port = endpoint.port;
        }
        if let Some(endpoint) = reader_endpoint {
            cache.reader_endpoint_address = endpoint.host;
            cache.reader_endpoint_port = endpoint.port;
        }
    }
}

/// Close the socket — or, for a Memcached cluster, every one of its nodes' sockets — a cache
/// cluster was served on: the delete, which takes the ports and every connection on them with
/// the handles.
pub fn close_cache_cluster_data_plane(
    store: &mut super::ComAmazonawsElasticacheAmazonelasticachev9State,
    cache_cluster_id: &str,
    replication_group_id: Option<&str>,
) {
    let identity = match replication_group_id {
        Some(group) => CacheIdentity::ReplicationGroupMember {
            replication_group_id: group.to_string(),
            cache_cluster_id: cache_cluster_id.to_string(),
        },
        None => CacheIdentity::CacheCluster {
            cache_cluster_id: cache_cluster_id.to_string(),
        },
    };
    store.cache_data_planes.remove(&identity);
    // A Memcached cluster is served by one socket per NODE ([`serve_memcached_nodes`]), and
    // every one of them goes with the cluster: a port left open would keep answering for a
    // cache nothing holds.
    let node_ids: Vec<String> = store
        .cache_clusters
        .get(cache_cluster_id)
        .map(|cluster| {
            cluster
                .nodes
                .iter()
                .map(|node| node.cache_node_id.clone())
                .collect()
        })
        .unwrap_or_default();
    for cache_node_id in node_ids {
        store
            .cache_data_planes
            .remove(&CacheIdentity::CacheClusterNode {
                cache_cluster_id: cache_cluster_id.to_string(),
                cache_node_id,
            });
    }
    store
        .cache_data_planes
        .remove(&CacheIdentity::CacheClusterConfiguration {
            cache_cluster_id: cache_cluster_id.to_string(),
        });
}

/// The keyspace the member cluster `cache_cluster_id` of the replication group
/// `replication_group_id` is served out of, if this emulator serves one for it.
///
/// What a cache HOLDS, so a cluster that outlives the group it was a member of —
/// the primary a `DeleteReplicationGroup` retains — is served the same data on
/// its own socket rather than starting empty.
pub fn member_cluster_keyspace(
    store: &super::ComAmazonawsElasticacheAmazonelasticachev9State,
    replication_group_id: &str,
    cache_cluster_id: &str,
) -> Option<SharedKeyspace> {
    let identity = CacheIdentity::ReplicationGroupMember {
        replication_group_id: replication_group_id.to_string(),
        cache_cluster_id: cache_cluster_id.to_string(),
    };
    store
        .cache_data_planes
        .get(&identity)
        .map(|plane| Arc::clone(plane.keyspace()))
}

/// Close every socket a replication group's members were served on, and withdraw the names its
/// roles answered at ([`role_routing`]).
pub fn close_replication_group_data_plane(
    store: &mut super::ComAmazonawsElasticacheAmazonelasticachev9State,
    replication_group_id: &str,
) {
    let members = store
        .replication_groups
        .get(replication_group_id)
        .map(super::ReplicationGroupRecord::member_clusters)
        .unwrap_or_default();
    for member in members {
        close_cache_cluster_data_plane(store, &member, Some(replication_group_id));
    }
    store.cache_data_planes.remove_group_roles(replication_group_id);
}

/// Close the sockets a serverless cache was served on — both of its endpoints, because
/// both were opened for it.
pub fn close_serverless_cache_data_plane(
    store: &mut super::ComAmazonawsElasticacheAmazonelasticachev9State,
    name: &str,
) {
    for identity in [
        CacheIdentity::ServerlessCache {
            name: name.to_string(),
        },
        CacheIdentity::ServerlessCacheReader {
            name: name.to_string(),
        },
    ] {
        store.cache_data_planes.remove(&identity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a node of a cache placed in the account's VPC is published at an address of its
    /// own in the IPv4 loopback block — unique per node and the same on every read — wherever
    /// its socket is dialable in that block; at none at all where the dialable address is
    /// outside that block, because this emulator then holds no second address of that same
    /// interface and family to give the node.
    ///
    /// The rows span what the reading generalises over: WHICH address the socket is dialable at
    /// (the loopback address the core binds by default, another address of that block, an IPv6
    /// loopback one, a routable one, and a value that is no address at all) and WHICH port the
    /// core assigned it, including two ports whose high byte differs.
    #[test]
    fn a_node_is_published_at_its_own_address_wherever_its_socket_is_dialable_on_loopback() {
        let rows: &[(&str, &str, i32, Option<&str>)] = &[
            // Dialable in the loopback block: the node's own spelling of it, carrying its own
            // port, which is the address this node's own plane is recorded as answering at.
            ("the interface the core binds by default", "127.0.0.1", 38189, Some("127.0.149.45")),
            ("another port of that same interface", "127.0.0.1", 38190, Some("127.0.149.46")),
            ("a port in another high byte", "127.0.0.1", 1024, Some("127.0.4.0")),
            ("another address of the same block", "127.0.0.5", 40000, Some("127.0.156.64")),
            // Dialable outside the IPv4 loopback block: no second address of that interface and
            // family, so the node keeps the one its socket answers on.
            ("an IPv6 loopback address", "[::1]", 38191, None),
            ("a routable address", "10.4.1.9", 38192, None),
            ("a value that is no address at all", "localhost", 38193, None),
        ];
        let mut published: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for (case, host, port, expected) in rows {
            let address = own_node_address(host, *port);
            assert_eq!(
                address.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for a socket dialable at {host}:{port}, \
                 got {address:?}"
            );
            if let Some(address) = address {
                assert!(
                    published.insert(address.clone()),
                    "case {case:?}: {address} is already published by another node"
                );
            }
        }
    }

    /// One row of [`an_endpoint_publishes_its_caches_engine_port_at_an_address_of_its_own`]: what
    /// the socket is, what the cache publishes, and the pair that makes.
    struct PublishedRow {
        /// What this row is, named in the assertion.
        case: &'static str,
        /// The host the core says the socket is dialable at, and the port it assigned it.
        socket: (&'static str, i32),
        /// The port the cache's ENGINE accepts connections on, and `None` for a cache that
        /// publishes the port the core assigned instead.
        engine_port: Option<i32>,
        /// Whether the cache sits in a VPC of the account.
        in_vpc: bool,
        /// The address the core bound its listeners on.
        bound: &'static str,
        /// The `host:port` the control plane publishes.
        published: (&'static str, i32),
    }

    /// RULE: what an endpoint PUBLISHES is the port its cache's ENGINE accepts connections on, at
    /// an address of that endpoint's own in the loopback block the core bound its socket on — so
    /// every endpoint of one cache carries the one port, on every read and on every run, and the
    /// endpoints are told apart by their addresses. A cache that publishes no port of its own keeps
    /// the address its socket answers on, which its socket's port already tells apart.
    ///
    /// The rows span what the rule generalises over: whether the cache publishes a port of its own
    /// and which one (an engine default, a port of the client's choosing), WHICH port the core
    /// assigned the socket (two sockets of one cache, and one in another high byte), whether the
    /// cache sits in a VPC of the account, and WHICH address the core bound on (the loopback
    /// address it binds by default, every local address of the interface, a routable one, an IPv6
    /// one).
    #[test]
    fn an_endpoint_publishes_its_caches_engine_port_at_an_address_of_its_own() {
        // (case, the host the socket is dialable at, the port the core assigned it, the port the
        // cache's engine accepts connections on, whether the cache is in a VPC of the account, the
        // address the core bound on, the pair published)
        let rows: &[PublishedRow] = &[
            PublishedRow {
                case: "a cluster on the engine's own port, in the account's VPC",
                socket: ("127.0.0.1", 38189),
                engine_port: Some(6379),
                in_vpc: true,
                bound: "127.0.0.1",
                published: ("127.0.149.45", 6379),
            },
            PublishedRow {
                case: "a second endpoint of that same cache, on its own socket",
                socket: ("127.0.0.1", 38190),
                engine_port: Some(6379),
                in_vpc: true,
                bound: "127.0.0.1",
                published: ("127.0.149.46", 6379),
            },
            PublishedRow {
                case: "a memcached cluster on a port of the client's choosing, in no VPC",
                socket: ("127.0.0.1", 1024),
                engine_port: Some(11222),
                in_vpc: false,
                bound: "127.0.0.1",
                published: ("127.0.4.0", 11222),
            },
            PublishedRow {
                case: "a cache publishing the port the core assigned its socket",
                socket: ("127.0.0.1", 38189),
                engine_port: None,
                in_vpc: true,
                bound: "127.0.0.1",
                published: ("127.0.0.1", 38189),
            },
            PublishedRow {
                case: "the same under a bind that took every local address of the interface",
                socket: ("127.0.0.1", 38189),
                engine_port: None,
                in_vpc: true,
                bound: "0.0.0.0",
                published: ("127.0.149.45", 38189),
            },
            PublishedRow {
                case: "a cluster served on a routable bind, which has no loopback block to carve",
                socket: ("10.4.1.9", 38192),
                engine_port: Some(6379),
                in_vpc: true,
                bound: "10.4.1.9",
                published: ("10.4.1.9", 6379),
            },
            PublishedRow {
                case: "a cluster served on an IPv6 bind, for the same reason",
                socket: ("[::1]", 38191),
                engine_port: Some(6379),
                in_vpc: true,
                bound: "::1",
                published: ("[::1]", 6379),
            },
        ];
        for row in rows {
            let bound: ::std::net::IpAddr = row
                .bound
                .trim_matches(['[', ']'])
                .parse()
                .expect("the row names a bind address");
            let (host, socket_port) = row.socket;
            let published =
                published_endpoint_host(host, socket_port, row.engine_port, row.in_vpc, bound);
            let pair = (
                published.as_str(),
                row.engine_port.unwrap_or(socket_port),
            );
            assert_eq!(
                pair, row.published,
                "case {:?}: a socket dialable at {host}:{socket_port} serving a cache on {:?} must \
                 publish {:?}, got {pair:?}",
                row.case, row.engine_port, row.published
            );
        }
    }

    /// RULE: an endpoint of a cache placed in the account's VPC is published at an address of its
    /// OWN where a connection to such an address is ACCEPTED — where the core's bind takes every
    /// local address of the interface — and at the address its own socket answers on otherwise,
    /// because a socket bound on one address of an interface accepts a connection at that address
    /// and at no other.
    ///
    /// The rows span what the reading generalises over: WHICH address the core bound the socket
    /// on (every local address of the interface, the one loopback address it binds by default, an
    /// operator's routable one, every local IPv6 address).
    #[test]
    fn an_endpoints_own_address_is_published_where_a_connection_to_it_is_accepted() {
        let rows: &[(&str, &str, bool)] = &[
            // Bound on every local address of the interface: every address of the loopback block
            // accepts a connection there, so the endpoint's own is published.
            ("every local address of the interface", "0.0.0.0", true),
            ("every local address, IPv6", "::", true),
            // Bound on ONE address: nothing answers at a second address of that interface, so
            // the endpoint carries the address its own socket answers on.
            ("the one loopback address the core binds by default", "127.0.0.1", false),
            ("an operator's routable address", "10.4.1.9", false),
            ("an operator's IPv6 address", "[fd00::1]", false),
        ];
        for (case, bound, expected) in rows {
            let bound: ::std::net::IpAddr = bound
                .trim_matches(['[', ']'])
                .parse()
                .expect("the row names a bind address");
            let answered = publishes_an_address_of_its_own(bound);
            assert_eq!(
                answered, *expected,
                "case {case:?}: an endpoint of a cache bound on {bound} must carry an address of \
                 its own: {expected}, got {answered}"
            );
        }
    }
}
