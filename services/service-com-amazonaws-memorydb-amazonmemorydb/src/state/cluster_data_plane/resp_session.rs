// SPDX-License-Identifier: CC0-1.0

//! The SESSION a client has on a cluster's socket: the RESP server itself.
//!
//! One of these runs per accepted connection. It reads commands off the connection, decides
//! what the session may do — which cluster it reached, which user it is, and whether that
//! user may run this command on these keys — and answers out of the cluster's keyspace.
//! The core owns the socket, the TLS, the idle timeout and the connection caps; this owns
//! only the protocol.
//!
//! The protocol itself is the tree's one implementation of it: the framing, the command
//! catalog, the keyspace the commands run against and the reading of a Valkey / Redis OSS
//! ACL access string come from the ElastiCache crate's data plane, because a MemoryDB
//! cluster runs the same engine over the same wire. What is MemoryDB's own and lives here is
//! WHO a session is (the users the cluster's ACL holds), WHAT the cluster is (the engine
//! identity, the shard layout and the parameters the control plane published for it) and
//! which commands a MANAGED cluster does not carry at all ([`restricted_commands`]).
//!
//! Every fact a session is judged by is read from the STORE on each command rather than
//! captured when the connection was accepted, so a change the control plane makes while a
//! session is open — a user's access string narrowed, a member removed from the ACL, the
//! cluster deleted — is in force on the next command that session sends.
//!
//! # Bounds
//!
//! * the buffer one connection may fill is capped (`resp_frame::MAX_COMMAND_BYTES`), and a
//!   connection past it is answered a protocol error and closed;
//! * one read is at most [`READ_CHUNK`] bytes;
//! * the keyspace behind every command is itself bounded;
//! * the connection's idle timeout, its lifetime and the cap on how many may be open are
//!   the CORE's, which owns the socket.

mod container_commands;
mod engine_version_surface;
mod restricted_commands;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use ::emulator_server::{ListenerConn, NativeHandler};
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::access_control::AccessRules;
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::commands;
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::keyspace::{
    self, MAX_REPLY_BYTES,
};
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::resp_frame::{
    encoded, next_command, FrameError, Reply,
};
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::slot_routing;
use ::service_com_amazonaws_elasticache_amazonelasticachev9::state::transactions::{
    self, Pending, Transaction,
};
use ::tokio::io::{AsyncReadExt, AsyncWriteExt};

use self::restricted_commands::{is_removed_command, removed_subcommand_refusal};
use super::{ClusterFacts, SharedKeyspace};

/// How many bytes one read off a connection takes at most.
const READ_CHUNK: usize = 16 * 1024;

/// The protocol version this server speaks, which is the one a `HELLO` may ask for.
const PROTOCOL_VERSION: i64 = 2;

/// Every hash slot of the keyspace, which is what ONE socket of this emulator serves: a
/// cluster's whole keyspace is reachable at the one address the control plane publishes for
/// it, whatever shard layout the control plane holds ([`super::cluster_shard_routing`] is what
/// a client discovers that layout through).
///
/// The slots are `0..=16383`, the range the cluster protocol fixes — the
/// [`crate::state::TOTAL_SLOTS`] slots the control plane lays a cluster's shards over.
const EVERY_SLOT: (u16, u16) = (0, 16_383);

/// What a MemoryDB cluster's engine names ITSELF in the `HELLO` handshake, whichever engine
/// the control plane reports for the cluster.
///
/// MemoryDB serves a Redis-OSS-compatible server on every cluster, so the `server` field of
/// the handshake carries that one name on a Valkey cluster exactly as on a Redis OSS one — a
/// client fingerprinting the handshake is told the protocol family it is speaking, and not
/// which engine line the control plane provisioned. WHICH family that is, a client reads off
/// `INFO`'s own family-version line ([`Session::info`]).
const HANDSHAKE_SERVER_NAME: &str = crate::state::ENGINE_REDIS;

/// The commands this plane serves BESIDE the ones the shared catalog carries
/// ([`commands::CATALOG`]), each with the arity, key list and ACL categories the engine's own
/// record gives it.
///
/// `ACL` is the container command through which a client asks the engine about the access
/// control it is subject to. A MemoryDB cluster's ACL is the CONTROL plane's (`CreateACL` /
/// `UpdateACL`), so the subcommands that would edit it are not served; the one that reports
/// what the SESSION is subject to is, which is what a client confirms its identity with
/// after an `AUTH`.
const OWN_COMMANDS: &[commands::CommandSpec] = &[commands::CommandSpec {
    name: "acl",
    arity: -2,
    write: false,
    keys: None,
    categories: &["slow"],
}];

/// What every session on one cluster's socket is served from.
#[derive(Clone)]
pub struct ClusterSocket {
    /// The store, so each command is judged against the cluster as it is NOW.
    pub state: ::engine::ServiceState<crate::state::ComAmazonawsMemorydbAmazonmemorydbState>,
    /// Which cluster this socket serves, by its stored name.
    pub cluster_name: String,
    /// The cluster's data.
    pub keyspace: SharedKeyspace,
    /// The id the next connection on this socket reports as its `CLIENT ID`.
    pub next_connection_id: Arc<AtomicU64>,
}

impl ClusterSocket {
    /// The cluster as it is now: what the session's next command is judged against.
    fn facts(&self) -> ClusterFacts {
        super::cluster_facts(&self.settled_store(), &self.cluster_name)
    }

    /// The store with every change the CLOCK owes already materialised.
    ///
    /// A create or an update leaves the status it accepted owed by the clock; that change is
    /// due at its instant whether or not a control-plane read noticed it, so a session is
    /// judged against the cluster, the ACL and the users of THIS moment rather than the ones
    /// that were current when somebody last described them. It is the one write a session
    /// makes to the control plane's state.
    fn settled_store(
        &self,
    ) -> ::std::sync::MutexGuard<'_, crate::state::ComAmazonawsMemorydbAmazonmemorydbState> {
        let mut store = self.state.lock();
        store.settle(Instant::now());
        store
    }
}

/// The RESP server one cluster's socket answers with.
pub struct RespWire {
    socket: ClusterSocket,
}

impl RespWire {
    pub fn new(socket: ClusterSocket) -> Self {
        Self { socket }
    }
}

impl NativeHandler for RespWire {
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let socket = self.socket.clone();
        Box::pin(async move {
            let id = socket.next_connection_id.fetch_add(1, Ordering::Relaxed);
            let mut session = Session::new(socket, id);
            session.run(conn).await;
        })
    }
}

/// Who the session is: the user its last `AUTH` made it, and what that user may do.
#[derive(Debug, Clone)]
struct Identity {
    /// The user name the session acts as, as the engine's `ACL WHOAMI` reports it.
    user_name: String,
    rules: AccessRules,
    /// Whether the session has authenticated: a session acting as the cluster's default
    /// user has not.
    authenticated: bool,
}

/// One client's session on a cluster's socket.
struct Session {
    socket: ClusterSocket,
    connection_id: u64,
    /// What the session has authenticated as, if it has.
    identity: Option<Identity>,
    /// The name a `CLIENT SETNAME` gave this connection.
    client_name: String,
    /// The transaction this connection has open, if it has one: what a `MULTI` opens, what the
    /// commands after it are queued in, and what its `EXEC` runs.
    transaction: Transaction,
}

impl Session {
    fn new(socket: ClusterSocket, connection_id: u64) -> Self {
        Self {
            socket,
            connection_id,
            identity: None,
            client_name: String::new(),
            transaction: Transaction::default(),
        }
    }

    /// Read commands off `conn` and answer them until the client leaves, the command stream
    /// stops making sense, or the core severs the connection.
    async fn run(&mut self, mut conn: ListenerConn) {
        let mut buffered: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; READ_CHUNK];
        loop {
            // Everything already buffered, before another read: a client may pipeline.
            loop {
                match next_command(&buffered) {
                    Ok(Some((arguments, consumed))) => {
                        buffered.drain(..consumed);
                        if arguments.is_empty() {
                            continue;
                        }
                        let (reply, leaving) = self.answer(&arguments).await;
                        if let Some(reply) = reply {
                            if conn.write_all(&encoded(reply)).await.is_err() {
                                return;
                            }
                        }
                        if leaving {
                            let _ = conn.flush().await;
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let message = match error {
                            FrameError::Protocol(message) => message,
                            FrameError::TooLong => {
                                "ERR Protocol error: invalid multibulk length".to_string()
                            }
                        };
                        let _ = conn.write_all(&encoded(Reply::Error(message))).await;
                        let _ = conn.flush().await;
                        return;
                    }
                }
            }
            if conn.flush().await.is_err() {
                return;
            }
            match conn.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(read) => buffered.extend_from_slice(&chunk[..read]),
            }
        }
    }

    /// The reply one command gets, and whether the session ends with it.
    async fn answer(&mut self, arguments: &[Vec<u8>]) -> (Option<Reply>, bool) {
        let name = String::from_utf8_lossy(&arguments[0]).to_ascii_lowercase();
        let facts = self.socket.facts();
        if !facts.exists {
            // The cluster this socket served is gone; the port goes with it, and a command
            // that arrives in between is told so rather than answered out of a keyspace
            // nothing owns.
            return (
                Some(Reply::Error(
                    "ERR this cluster is no longer available".to_string(),
                )),
                true,
            );
        }
        let Some(spec) = command_spec(&name) else {
            // Quoted back as the client sent it.
            return self.refuse(commands::unknown_command(arguments));
        };
        // A subcommand the service takes away from a container command it otherwise serves
        // is missing from the CONTAINER, so it is refused before the session's own identity
        // and the command's arity come into it — exactly as a command the cluster does not
        // have at all is, just worded for the container
        // ([`restricted_commands::removed_subcommand_refusal`]).
        if let Some(refusal) = removed_subcommand_refusal(spec.name, arguments) {
            return self.refuse(refusal);
        }
        if !commands::arity_satisfied(spec, arguments) {
            return self.refuse(commands::wrong_arity(&name));
        }
        // The arguments the release this cluster RUNS takes: a form a later engine release
        // added is more arguments than the command takes here, which is the same
        // wrong-argument-count class the arity above is and not an unknown command
        // ([`engine_version_surface`]).
        if let Some(refusal) = engine_version_surface::earlier_release_refusal(
            spec.name,
            arguments,
            &facts.engine_version,
        ) {
            return self.refuse(refusal);
        }
        // `AUTH`, `HELLO` and `QUIT` are what a session that has not authenticated may
        // send: the first two are how it does, and the third is how it leaves.
        if name == "quit" {
            return (Some(Reply::ok()), true);
        }
        if name == "auth" {
            return (Some(self.authenticate(&facts, arguments)), false);
        }
        if name == "hello" {
            return (Some(self.hello(&facts, arguments)), false);
        }
        // WHO the session is, now that a command needs it: what its `AUTH` made it, or the
        // cluster's own default user where its ACL holds a usable one. The store's guard is
        // released before the answer below, so nothing of this service is held while the
        // session answers.
        let resolved = match self.identity.clone() {
            Some(identity) => Some(identity),
            None => super::default_identity(&self.socket.settled_store(), &facts).map(|identity| {
                Identity {
                    user_name: identity.user_name,
                    rules: identity.rules,
                    authenticated: false,
                }
            }),
        };
        // The cluster's ACL holds no user a session may act as without a credential, so
        // nothing is served until it authenticates as one that can.
        let Some(identity) = resolved else {
            return self.refuse(Reply::Error("NOAUTH Authentication required.".to_string()));
        };
        if !identity.authenticated && !identity.rules.enabled {
            return self.refuse(Reply::Error("NOAUTH Authentication required.".to_string()));
        }
        if !identity.rules.allows_command(spec.name, spec.categories) {
            return self.refuse(Reply::Error(format!(
                "NOPERM User {} has no permissions to run the '{}' command",
                identity.user_name, spec.name
            )));
        }
        let keys = commands::command_keys(spec, arguments);
        if keys
            .iter()
            .any(|key| !identity.rules.allows_key(key, spec.write))
        {
            return self.refuse(Reply::Error(NO_PERMISSION_FOR_A_KEY.to_string()));
        }
        // Every MemoryDB cluster is a cluster: its keyspace is divided into the protocol's
        // hash slots, so a command whose keys do not all hash to ONE slot is served by no
        // node and is refused with the engine's own `-CROSSSLOT` — which is what makes a
        // client put the keys of a multi-key command under one hash tag. One socket serves
        // this cluster's whole keyspace, so every slot is served here and no key is ever on
        // another node: `-MOVED` cannot arise, which is why the range handed in is the whole
        // of it.
        if let Some(refusal) = slot_routing::slot_refusal(&keys, Some(EVERY_SLOT), &[]) {
            return self.refuse(refusal.reply());
        }
        // Inside an open transaction block every command but the block's own is QUEUED rather
        // than run, which is what `EXEC` later runs ([`transactions`]). Reached only after the
        // checks above, so a command the session would have refused is refused here too rather
        // than queued.
        if self.transaction.is_open() && transactions::queued_rather_than_run(spec.name) {
            return (Some(self.transaction.queue(arguments)), false);
        }
        let reply = match spec.name {
            "ping" => match arguments.len() {
                1 => Reply::Status("PONG".to_string()),
                _ => Reply::Bulk(arguments[1].clone()),
            },
            "echo" => Reply::Bulk(arguments[1].clone()),
            "reset" => {
                self.identity = None;
                self.transaction.forget();
                Reply::Status("RESET".to_string())
            }
            "select" => match String::from_utf8_lossy(&arguments[1]).parse::<i64>() {
                // MemoryDB serves one database per cluster, which is database 0.
                Ok(0) => Reply::ok(),
                Ok(_) => Reply::Error("ERR DB index is out of range".to_string()),
                Err(_) => Reply::Error("ERR value is not an integer or out of range".to_string()),
            },
            "acl" => self.acl_command(&identity, arguments),
            "multi" => self.transaction.begin(),
            "discard" => self.transaction.discard(),
            "exec" => self.exec().await,
            "client" => self.client_command(arguments),
            "command" => command_command(arguments),
            "info" => Reply::Bulk(self.info(&facts).into_bytes()),
            "cluster" => self.cluster_command(arguments),
            _ => {
                let now = SystemTime::now();
                let limits = facts.limits;
                let mut keyspace = super::lock_keyspace(&self.socket.keyspace);
                keyspace.count_command();
                commands::execute(spec, arguments, &mut keyspace, &limits, now)
            }
        };
        (Some(reply), false)
    }

    /// The reply a command the session REFUSES gets, and the mark that refusal leaves on an
    /// open transaction block.
    ///
    /// A client that sent a command into a block was told it would be queued; one that was
    /// refused instead is not in the block, so its `EXEC` runs nothing and aborts rather than
    /// running a block that is missing a command ([`transactions`]).
    fn refuse(&mut self, reply: Reply) -> (Option<Reply>, bool) {
        self.transaction.note_refusal();
        (Some(reply), false)
    }

    /// `EXEC`: run the commands this connection queued, in the order it queued them, and
    /// answer one element per command — each being that command's own reply.
    ///
    /// The block runs one command at a time with the connection YIELDING between them, so a
    /// block of many commands neither holds the runtime nor outruns a cancellation or a
    /// shutdown, and the bytes the whole answer carries are bounded by what one reply may
    /// ([`commands::reply_too_large`]) rather than only per command — a short request cannot
    /// ask this process to hold an answer whose size the request chose.
    ///
    /// Boxed because it re-enters [`Session::answer`], which is what runs each queued command
    /// through the same checks and the same keyspace a command outside a block goes through.
    fn exec(&mut self) -> Pin<Box<dyn Future<Output = Reply> + Send + '_>> {
        Box::pin(async move {
            let queued = match self.transaction.take() {
                Pending::WithoutMulti => return transactions::exec_without_multi(),
                Pending::Aborted => return transactions::abort_reply(),
                Pending::Queued(queued) => queued,
            };
            let mut replies = Vec::with_capacity(queued.len());
            let mut carried = 0usize;
            for arguments in &queued {
                ::tokio::task::yield_now().await;
                let reply = self.answer(arguments).await.0.unwrap_or(Reply::Nil);
                carried = carried.saturating_add(reply.carried_bytes());
                if carried > MAX_REPLY_BYTES {
                    return commands::reply_too_large();
                }
                replies.push(reply);
            }
            Reply::Array(replies)
        })
    }

    /// `AUTH [user] password`: who the session acts as from here on.
    ///
    /// A MemoryDB cluster's credentials are its ACL's users, so the two-argument form names
    /// one of them and the one-argument form is the cluster's `default` user — the user a
    /// password-only `AUTH` authenticates as on an engine whose access control is an ACL.
    fn authenticate(&mut self, facts: &ClusterFacts, arguments: &[Vec<u8>]) -> Reply {
        let (user_name, secret) = match arguments.len() {
            2 => (
                crate::state::DEFAULT_USER_NAME.to_string(),
                String::from_utf8_lossy(&arguments[1]).to_string(),
            ),
            3 => (
                String::from_utf8_lossy(&arguments[1]).to_string(),
                String::from_utf8_lossy(&arguments[2]).to_string(),
            ),
            _ => return commands::wrong_arity("auth"),
        };
        match super::authenticate_cluster_user(
            &self.socket.settled_store(),
            facts,
            &user_name,
            &secret,
        ) {
            Some(identity) => {
                self.identity = Some(Identity {
                    user_name: identity.user_name,
                    rules: identity.rules,
                    authenticated: true,
                });
                Reply::ok()
            }
            // The engine's own answer, which says nothing about WHICH half was wrong.
            None => Reply::Error(
                "WRONGPASS invalid username-password pair or user is disabled.".to_string(),
            ),
        }
    }

    /// `HELLO [protover [AUTH user pass]]`: the handshake a client opens with to learn what
    /// it is talking to.
    ///
    /// This server speaks RESP2, so a client asking for another protocol version is told so
    /// with the engine's own `NOPROTO` rather than served a protocol it did not ask for.
    fn hello(&mut self, facts: &ClusterFacts, arguments: &[Vec<u8>]) -> Reply {
        if let Some(version) = arguments.get(1) {
            match String::from_utf8_lossy(version).parse::<i64>() {
                Ok(PROTOCOL_VERSION) => {}
                Ok(_) => {
                    return Reply::Error(
                        "NOPROTO sorry, this protocol version is not supported".to_string(),
                    )
                }
                Err(_) => return Reply::Error("NOPROTO unsupported protocol version".to_string()),
            }
        }
        // `HELLO … AUTH user pass` authenticates in the handshake.
        if let Some(position) = arguments
            .iter()
            .position(|argument| argument.eq_ignore_ascii_case(b"auth"))
        {
            let credential: Vec<Vec<u8>> = std::iter::once(b"auth".to_vec())
                .chain(arguments.iter().skip(position + 1).take(2).cloned())
                .collect();
            if credential.len() == 3 {
                if let Reply::Error(error) = self.authenticate(facts, &credential) {
                    return Reply::Error(error);
                }
            }
        }
        Reply::Array(vec![
            Reply::text("server"),
            // What the engine calls ITSELF, which is the protocol family and not the engine
            // line the control plane provisioned ([`HANDSHAKE_SERVER_NAME`]).
            Reply::text(HANDSHAKE_SERVER_NAME),
            Reply::text("version"),
            Reply::text(facts.engine_version.clone()),
            Reply::text("proto"),
            Reply::Integer(PROTOCOL_VERSION),
            Reply::text("id"),
            Reply::Integer(i64::try_from(self.connection_id).unwrap_or(i64::MAX)),
            Reply::text("mode"),
            // Every MemoryDB cluster is a cluster: its keyspace is spread over the shards
            // the control plane laid out for it.
            Reply::text("cluster"),
            Reply::text("role"),
            Reply::text("master"),
            Reply::text("modules"),
            Reply::Array(Vec::new()),
        ])
    }

    /// `ACL WHOAMI`: which user the connection is acting as, as the engine reports it.
    ///
    /// The name is the SESSION's own identity — the user its last `AUTH` made it, or the
    /// cluster's default user where it has not authenticated — so a client that re-authed a
    /// pooled connection is told the identity its next command will really be judged as.
    ///
    /// The subcommands that would EDIT the access control are not served at all: a MemoryDB
    /// cluster's users and ACLs are the control plane's resources (`CreateUser`,
    /// `UpdateUser`, `CreateACL`), so one a client asks the engine for never reaches here —
    /// it is refused at the container level by the dispatch
    /// ([`restricted_commands::removed_subcommand_refusal`]). What is left here is a
    /// subcommand the container simply does not have, which is the unknown-subcommand
    /// class.
    fn acl_command(&self, identity: &Identity, arguments: &[Vec<u8>]) -> Reply {
        let asked = match container_commands::asked(&container_commands::ACL, arguments) {
            container_commands::Asked::Refused(refusal) => return refusal,
            container_commands::Asked::Served(asked) => asked,
        };
        match asked {
            "whoami" => Reply::text(identity.user_name.clone()),
            "help" => container_commands::help(&container_commands::ACL),
            // Every name the container's own table carries is answered above; one it does
            // not was refused before this, so this arm only keeps the match total.
            _unserved => {
                container_commands::unknown_subcommand(&container_commands::ACL, arguments)
            }
        }
    }

    /// `CLIENT ID | SETNAME | GETNAME | SETINFO | INFO | HELP`: the connection's own
    /// metadata, which every client library sets as it connects.
    fn client_command(&mut self, arguments: &[Vec<u8>]) -> Reply {
        let asked = match container_commands::asked(&container_commands::CLIENT, arguments) {
            container_commands::Asked::Refused(refusal) => return refusal,
            container_commands::Asked::Served(asked) => asked,
        };
        match asked {
            "id" => Reply::Integer(i64::try_from(self.connection_id).unwrap_or(i64::MAX)),
            "setname" => {
                // The container's table records this subcommand's arity, so the argument is
                // there; the guard is the one place its absence would be worded, rather than
                // an index that would panic if the table and this arm ever disagreed.
                let Some(name) = arguments.get(2) else {
                    return container_commands::wrong_arity(&container_commands::CLIENT, asked);
                };
                self.client_name = String::from_utf8_lossy(name).to_string();
                Reply::ok()
            }
            "getname" => {
                if self.client_name.is_empty() {
                    Reply::Nil
                } else {
                    Reply::text(self.client_name.clone())
                }
            }
            // The library name and version a client announces, which this server keeps
            // nothing of.
            "setinfo" => Reply::ok(),
            "info" => Reply::text(format!(
                "id={} name={} resp={PROTOCOL_VERSION}",
                self.connection_id, self.client_name
            )),
            "help" => container_commands::help(&container_commands::CLIENT),
            // Every name the container's own table carries is answered above; one it does
            // not was refused before this, so this arm only keeps the match total.
            _unserved => {
                container_commands::unknown_subcommand(&container_commands::CLIENT, arguments)
            }
        }
    }

    /// `INFO`: what this cluster is and what its keyspace holds, every line of it read off
    /// the cluster's own record and its keyspace's own counters.
    fn info(&self, facts: &ClusterFacts) -> String {
        let now = SystemTime::now();
        let mut keyspace = super::lock_keyspace(&self.socket.keyspace);
        let keys = keyspace.len(now);
        let used = keyspace.used_bytes();
        format!(
            "# Server\r\nredis_version:{version}\r\nserver_name:{engine}\r\n{family_version}\
             redis_mode:cluster\r\n\
             \r\n# Clients\r\nconnected_clients:1\r\n\
             \r\n# Memory\r\nused_memory:{used}\r\nmaxmemory:{maxmemory}\r\n\
             \r\n# Stats\r\ntotal_commands_processed:{commands}\r\nkeyspace_hits:{hits}\r\n\
             keyspace_misses:{misses}\r\nexpired_keys:{expired}\r\nevicted_keys:{evicted}\r\n\
             \r\n# Replication\r\nrole:master\r\n\
             \r\n# Cluster\r\ncluster_enabled:1\r\n\
             \r\n# Keyspace\r\ndb0:keys={keys},expires=0,avg_ttl=0\r\n",
            version = facts.engine_version,
            engine = facts.engine,
            family_version = family_version_line(facts),
            maxmemory = facts.limits.max_bytes,
            commands = keyspace.commands_processed,
            hits = keyspace.keyspace_hits,
            misses = keyspace.keyspace_misses,
            expired = keyspace.expired_keys,
            evicted = keyspace.evicted_keys,
        )
    }

    /// `CLUSTER <subcommand>`: the cluster's own partition, as a cluster-aware client
    /// discovers it.
    ///
    /// Every answer is built from the shard layout the control plane holds for this cluster
    /// and the address this emulator serves it at ([`super::cluster_shard_routing`]), so
    /// what a client discovers is where it really reaches the cluster.
    fn cluster_command(&self, arguments: &[Vec<u8>]) -> Reply {
        let asked = match container_commands::asked(&container_commands::CLUSTER, arguments) {
            container_commands::Asked::Refused(refusal) => return refusal,
            container_commands::Asked::Served(asked) => asked,
        };
        let map =
            &super::cluster_shard_routing(&self.socket.state.lock(), &self.socket.cluster_name);
        match asked {
            "info" => {
                let assigned: u32 = map
                    .iter()
                    .map(|shard| u32::from(shard.slots.1 - shard.slots.0) + 1)
                    .sum();
                let nodes: usize = map.iter().map(|shard| shard.nodes.len()).sum();
                Reply::Bulk(
                    format!(
                        "cluster_enabled:1\r\ncluster_state:ok\r\ncluster_slots_assigned:{}\r\n\
                         cluster_known_nodes:{}\r\ncluster_size:{}\r\n",
                        assigned,
                        nodes.max(1),
                        map.len().max(1),
                    )
                    .into_bytes(),
                )
            }
            "slots" => slot_routing::cluster_slots_reply(map),
            "shards" => slot_routing::cluster_shards_reply(map),
            "nodes" => slot_routing::cluster_nodes_reply(map, self.node_name().as_deref()),
            "myid" => match self.node_name() {
                Some(name) => Reply::text(name),
                None => Reply::Error("ERR This instance has no node id".to_string()),
            },
            "keyslot" => {
                // As in [`Session::client_command`]: the table records the arity, and the
                // guard is where its absence would be worded.
                let Some(key) = arguments.get(2) else {
                    return container_commands::wrong_arity(&container_commands::CLUSTER, asked);
                };
                Reply::Integer(i64::from(slot_routing::key_slot(&String::from_utf8_lossy(
                    key,
                ))))
            }
            "help" => container_commands::help(&container_commands::CLUSTER),
            // Every name the container's own table carries is answered above; one it does
            // not was refused before this, so this arm only keeps the match total.
            _unserved => {
                container_commands::unknown_subcommand(&container_commands::CLUSTER, arguments)
            }
        }
    }

    /// The engine's own name for the node a session is talking to: the first node of the
    /// cluster's first shard, which is the node this socket serves — one socket serves the
    /// cluster's whole keyspace.
    fn node_name(&self) -> Option<String> {
        let store = self.socket.state.lock();
        let node = store
            .clusters
            .get(&self.socket.cluster_name)?
            .shards
            .first()?
            .nodes
            .first()?
            .name
            .clone();
        Some(slot_routing::node_name(&node))
    }
}

/// The record of the command `name` as this plane serves it: the shared catalog's
/// ([`commands::spec`]), and MemoryDB's own entries beside it — so a command this plane
/// answers is dispatched with an arity, a key list and the ACL categories of its own, rather
/// than being refused as one the engine does not have.
///
/// A command a MANAGED cluster does not carry ([`restricted_commands::is_removed_command`])
/// has no record here at all, so it is refused as a command the server does not have, before
/// its arity or the session's permissions are ever looked at.
fn command_spec(name: &str) -> Option<&'static commands::CommandSpec> {
    if is_removed_command(name) {
        return None;
    }
    commands::spec(name).or_else(|| OWN_COMMANDS.iter().find(|spec| spec.name == name))
}

/// The `INFO` line that announces the engine FAMILY the control plane reports for a cluster,
/// carrying the version it reports with it — and nothing at all for a cluster whose family
/// the Redis-OSS version line already names.
///
/// A MemoryDB cluster's handshake names the Redis-OSS-compatible server it serves
/// ([`HANDSHAKE_SERVER_NAME`]) whatever engine it runs, so this line is where a client that
/// asks which family the cluster really runs reads it: a Valkey cluster carries its own
/// family's version line, and a Redis OSS one carries none.
fn family_version_line(facts: &ClusterFacts) -> String {
    match facts.engine == crate::state::ENGINE_VALKEY {
        true => format!("valkey_version:{}\r\n", facts.engine_version),
        false => String::new(),
    }
}

/// What a session is refused a command with when one of the KEYS it names is outside the key
/// patterns of the user the session acts as.
///
/// Fixed text: it names neither the user nor the key nor the command, which is what keeps a
/// refusal about the keyspace out of the reply's own words. A refusal about the COMMAND is a
/// different class and names both the user and the command it ran.
const NO_PERMISSION_FOR_A_KEY: &str = "NOPERM No permissions to access a key";

/// `COMMAND` / `COMMAND COUNT` / `COMMAND LIST` / `COMMAND DOCS`: how many commands this
/// server serves and which they are, counted off the catalog itself so what it reports is
/// what it runs.
fn command_command(arguments: &[Vec<u8>]) -> Reply {
    // The catalog MINUS what a managed cluster does not carry, so the set this server
    // reports is the set it answers.
    let served = || {
        commands::CATALOG
            .iter()
            .chain(OWN_COMMANDS)
            .filter(|spec| !is_removed_command(spec.name))
    };
    // The catalog as a list of its names, which is what a client asking for the whole thing
    // can be told about a server that publishes no per-command metadata. `COMMAND` is the one
    // container whose subcommand is OPTIONAL, so this form is answered before the subcommand
    // surface below.
    if arguments.len() == 1 {
        return Reply::Array(served().map(|spec| Reply::text(spec.name)).collect());
    }
    let asked = match container_commands::asked(&container_commands::COMMAND, arguments) {
        container_commands::Asked::Refused(refusal) => return refusal,
        container_commands::Asked::Served(asked) => asked,
    };
    match asked {
        "count" => Reply::Integer(i64::try_from(served().count()).unwrap_or(i64::MAX)),
        "list" => match listed(arguments) {
            Ok(selected) => Reply::Array(selected.into_iter().map(Reply::text).collect()),
            Err(refusal) => refusal,
        },
        // The per-command metadata this server publishes none of: no record rather than one
        // it would have to invent.
        "docs" | "info" => Reply::Array(Vec::new()),
        "help" => container_commands::help(&container_commands::COMMAND),
        // Every name the container's own table carries is answered above; one it does not
        // was refused before this, so this arm only keeps the match total.
        _unserved => container_commands::unknown_subcommand(&container_commands::COMMAND, arguments),
    }
}

/// The names `COMMAND LIST [FILTERBY MODULE <module> | ACLCAT <category> | PATTERN <glob>]`
/// reports, or the refusal a request states no filter this server knows with.
///
/// Every selection is made off the catalog this server DISPATCHES from, each command's own
/// record deciding it — the ACL categories the record carries and the glob the engine reads a
/// pattern by ([`commands`], `keyspace::glob_matches`) — so what the reply lists is what the
/// filter really selects rather than the whole catalog under a filter nothing applied. A
/// filter naming a MODULE selects nothing, because this server loads no module at all (its
/// handshake announces none).
fn listed(arguments: &[Vec<u8>]) -> Result<Vec<&'static str>, Reply> {
    let served = || {
        commands::CATALOG
            .iter()
            .chain(OWN_COMMANDS)
            .filter(|spec| !is_removed_command(spec.name))
    };
    let Some(filter) = arguments.get(2) else {
        return Ok(served().map(|spec| spec.name).collect());
    };
    // "FILTERBY" and exactly one filter of one argument: anything else is a form of the
    // subcommand this server does not have, which is the engine's own syntax error rather
    // than a list answered as if the filter had been read.
    if !filter.eq_ignore_ascii_case(b"filterby") || arguments.len() != 5 {
        return Err(Reply::Error(SYNTAX_ERROR.to_string()));
    }
    let selected = String::from_utf8_lossy(&arguments[4]).to_string();
    match String::from_utf8_lossy(&arguments[3])
        .to_ascii_lowercase()
        .as_str()
    {
        "module" => Ok(Vec::new()),
        "aclcat" => {
            let category = selected.to_ascii_lowercase();
            Ok(served()
                .filter(|spec| spec.categories.contains(&category.as_str()))
                .map(|spec| spec.name)
                .collect())
        }
        "pattern" => Ok(served()
            .filter(|spec| keyspace::glob_matches(&selected, spec.name))
            .map(|spec| spec.name)
            .collect()),
        _unknown => Err(Reply::Error(SYNTAX_ERROR.to_string())),
    }
}

/// The engine's own refusal of a command whose arguments it cannot read as a form of that
/// command: fixed text, naming nothing of the request.
const SYNTAX_ERROR: &str = "ERR syntax error";
