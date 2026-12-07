// SPDX-License-Identifier: CC0-1.0

//! The DATA plane of Amazon Keyspaces: the socket a Cassandra client opens, the native binary
//! protocol it speaks there, and the rows it reads and writes in this service's own state.
//!
//! RULE: a service whose data plane is a native-protocol endpoint ANSWERS that protocol on an
//! address a client of this machine can reach. Amazon Keyspaces models a control plane only —
//! 19 operations that create and report keyspaces, tables and types, and not one that writes
//! or reads a row — because its data plane is not an AWS API at all: a client stores and
//! queries rows over the Apache Cassandra native binary protocol, on the endpoint the service
//! publishes for the Region (`cassandra.<region>.amazonaws.com`, port 9142 for the TLS wire).
//! So the rows a table holds are reachable only if this emulator serves that protocol, and an
//! emulator that publishes the endpoint without answering on it leaves every row-level
//! behaviour of the service unobservable.
//!
//! The socket is the CORE's ([`::emulator_server::Listeners::tcp_plaintext`]): the core owns
//! the bind interface (loopback unless the operator says otherwise), the port, the TLS
//! certificate and key, the handshake deadline, the connection caps, the idle timeout and the
//! teardown, and this module only hands it the protocol handler. The encryption is negotiated
//! IN BAND ([`::service_common::in_band_tls`], the tree's one reading of that): a connection
//! whose first byte opens a TLS record is handed to the core's own TLS server and everything
//! after it is read decrypted — which is how a driver dialling the TLS port connects — and a
//! connection that opens with a protocol frame is read as it stands.
//!
//! ONE plane per REGION, because the endpoint Amazon Keyspaces publishes is regional and a
//! keyspace is a resource of one Region ([`crate::state::ComAmazonawsKeyspacesKeyspacesserviceState`]):
//! the plane a Region's first keyspace opens serves that Region's keyspaces and nothing else.
//! It is opened by `CreateKeyspace` — the call that makes the thing a client will be
//! addressing, and the one every table of the Region arrives under — once that create has been
//! ACCEPTED, so a refused request opens nothing; it is idempotent, and its handle lives on the
//! store, so dropping the store closes the port and severs every connection on it.
//!
//! WHICH PORT the socket lands on is the core's decision and not this service's ([`CQL_PORT`]),
//! so the plane records itself as answering BOTH at the socket's own `host:port` and at the
//! endpoint a Cassandra client composes for the Region — `cassandra.<region>.amazonaws.com`
//! completed with the protocol's own port — in the tree's register of the planes this emulator
//! serves in process ([`::service_common::dialable_data_planes`]).
//!
//! The statements themselves are read by a maintained CQL3 grammar
//! (`cql3_parser`, `super::session`), never by a hand-written subset of the language. That
//! grammar is a NATIVE component — it links the C `tree-sitter` runtime through FFI, which the
//! crate root's `forbid(unsafe_code)` does not reach, and its build script compiles that C on
//! the builder's machine — so what reaches it is bounded here: a statement longer than this
//! plane reads is refused before the grammar sees it, a nested type expression is read only to
//! a fixed depth ([`rows::MAX_TYPE_DEPTH`]), and the frame carrying a statement is capped
//! before it is allocated ([`protocol`]).
//!
//! WHAT RUNS a parsed statement is this crate's own ([`execute`], [`read`], [`write`]) rather
//! than an engine's, and that is a decision rather than an omission. Apache Cassandra is a JVM
//! SERVER: there is no in-process CQL engine to embed the way a SQL-wire plane embeds SQLite,
//! and this emulator runs no container and no external process, so an engine is not available
//! to be contained. What a real component IS taken for is the part that reads untrusted text —
//! the grammar above. Running a statement reaches no host primitive at all: no socket, no HTTP
//! client, no subprocess, no filesystem, no ambient environment, no dynamic import and no FFI
//! is reachable from a statement, because the whole of what a statement can touch is this
//! service's own store. And it FAILS CLOSED: a statement kind, a restriction, a condition, a
//! function or a catalog view this plane does not serve is refused with the protocol's own
//! invalid-query error naming what it was, never answered with a plausible result.
//!
//! What a statement sees is the state the control plane owns, never a copy of it
//! ([`execute`]), and what it writes are the rows of the very table `GetTable` reports
//! ([`rows`]).

use ::std::sync::Arc;

use ::cql3_parser::common::Operand;
use ::emulator_server::ResourceListener;

use self::protocol::{decode_value, ResultSet};
use self::rows::{ColumnType, CqlValue};
use self::system_catalog::NodeIdentity;

pub mod execute;
pub mod protocol;
pub mod read;
pub mod rows;
pub mod schema;
pub mod session;
pub mod system_catalog;
pub mod write;

/// The service that opened the socket, as the register of the planes this emulator serves in
/// process names it: this service's own SigV4 signing name
/// ([`crate::state::ARN_NAMESPACE`]), since the CQL endpoint is the Amazon Keyspaces data
/// plane.
const SIGNING_NAME: &str = crate::state::ARN_NAMESPACE;

/// The port a Cassandra client DIALS this service's data plane on: the TLS port Amazon
/// Keyspaces publishes for the Apache Cassandra native binary protocol, which a client
/// supplies itself because the service publishes no port member to read it from.
///
/// WHICH port the socket this module opens lands on is the one thing the CORE decides rather
/// than this service: `tcp_plaintext` takes neither an address nor a port
/// (`vendor/server/src/listeners.rs`), so the socket is bound on a port of the core's choosing
/// and this port cannot be bound here. A client INSIDE this emulator is served at it
/// regardless: the plane records itself as answering at the published endpoint completed with
/// this port, beside the socket's own authority
/// ([`::service_common::dialable_data_planes`], the tree's one register of the planes it has
/// opened) — the same reading the IVS contribute plane publishes the port its own recipe
/// appends by.
pub const CQL_PORT: u16 = 9142;

/// The endpoint prefix Amazon Keyspaces publishes its regional data plane under, which is the
/// host a Cassandra client is configured with (`cassandra.<region>.amazonaws.com`). It is this
/// service's own `endpointPrefix`, which is also its signing name.
const ENDPOINT_PREFIX: &str = crate::state::ARN_NAMESPACE;

/// What running one statement answers with.
#[derive(Debug, Clone)]
pub enum Answer {
    /// The statement applied and returns no row, which is what a plain write answers.
    Void,
    /// The rows the statement returns: a read's result, or the one row a conditional write
    /// reports its outcome in.
    Rows(ResultSet),
    /// The connection now addresses this keyspace, which is what a `USE` answers.
    SetKeyspace(String),
    /// The statement was refused, and nothing it would have written was applied.
    Refused(Refusal),
}

/// Why a statement was refused: the protocol's own error code, and the message the client
/// reads.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub code: i32,
    pub message: String,
}

impl Refusal {
    /// An INVALID query: the statement parses, but what it names or asks for is not valid —
    /// the code every refusal of a statement's own content carries.
    #[must_use]
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: protocol::error_code::INVALID,
            message: message.into(),
        }
    }

    /// A statement that does not parse at all.
    #[must_use]
    pub fn syntax(message: impl Into<String>) -> Self {
        Self {
            code: protocol::error_code::SYNTAX_ERROR,
            message: message.into(),
        }
    }

    /// A write the coordinator has no capacity for.
    #[must_use]
    pub fn overloaded(message: impl Into<String>) -> Self {
        Self {
            code: protocol::error_code::OVERLOADED,
            message: message.into(),
        }
    }

    /// The refusal of a statement that names a TABLE the keyspace does not have: the fixed
    /// text `unconfigured table `, then the keyspace and the table the statement named.
    ///
    /// This is the one refusal a statement addressing an absent table carries, read or write,
    /// and it is answered before anything is applied — so the write that was refused stored
    /// nothing, and the table, once created, is empty.
    #[must_use]
    pub fn unconfigured(keyspace: &str, table: &str) -> Self {
        Self::invalid(format!("unconfigured table {keyspace}.{table}"))
    }

    /// The refusal of a statement that names a keyspace this Region does not hold.
    #[must_use]
    pub fn keyspace_missing(keyspace: &str) -> Self {
        Self::invalid(format!("Keyspace {keyspace} does not exist"))
    }

    /// The refusal of a statement that names no keyspace on a connection that is using none.
    #[must_use]
    pub fn no_keyspace() -> Self {
        Self::invalid(
            "No keyspace has been specified. USE a keyspace, or explicitly specify \
             keyspace.tablename",
        )
    }
}

/// The values a client BOUND to a statement, in the order the statement's own parameters are
/// resolved in.
///
/// A prepared statement carries a `?` where a value goes and the values arrive with the
/// EXECUTE, so a parameter is resolved by taking the next bound value and reading it as the
/// type of the column it was written for — which is the same reading a literal of that column
/// gets ([`literal_value`]).
#[derive(Debug, Default)]
pub struct Bindings {
    values: Vec<Option<Vec<u8>>>,
    next: ::std::cell::Cell<usize>,
}

impl Bindings {
    #[must_use]
    pub fn new(values: Vec<Option<Vec<u8>>>) -> Self {
        Self {
            values,
            next: ::std::cell::Cell::new(0),
        }
    }

    /// The next bound value, or `None` when the statement asks for more than the client bound.
    fn take(&self) -> Option<Option<Vec<u8>>> {
        let at = self.next.get();
        self.next.set(at + 1);
        self.values.get(at).cloned()
    }
}

/// The value one operand names for a column of `declared` type.
///
/// A literal is read as that type ([`CqlValue::parse`]); a parameter takes the next value the
/// client bound and reads it in the type's own wire representation; a reference to another
/// column is no value at all and is refused.
pub fn literal_value(
    operand: &Operand,
    declared: &ColumnType,
    column: &str,
    bindings: &Bindings,
) -> Result<CqlValue, Refusal> {
    match operand {
        Operand::Null => Ok(CqlValue::Null),
        Operand::Param(_) => {
            let bound = bindings.take().ok_or_else(|| {
                Refusal::invalid(format!(
                    "There were not enough bound values for the markers in the statement, at \
                     \"{column}\""
                ))
            })?;
            match bound {
                None => Ok(CqlValue::Null),
                Some(bytes) => decode_value(&bytes, declared).ok_or_else(|| {
                    Refusal::invalid(format!(
                        "Invalid value for \"{column}\" of type {}",
                        declared.name()
                    ))
                }),
            }
        }
        Operand::Column(named) => Err(Refusal::invalid(format!(
            "Undefined column name {}",
            schema::spelled(named)
        ))),
        Operand::Func(text) => Err(Refusal::invalid(format!("Unknown function {text}"))),
        // Every other operand carries its own literal text, which `Display` writes back
        // exactly as CQL spells it — a constant, a collection or a tuple.
        other => parse_literal_text(&other.to_string(), declared, column),
    }
}

/// One literal's value for a column of `declared` type, with the refusal CQL words for a
/// constant that type cannot be read from.
pub fn parse_literal_text(
    literal: &str,
    declared: &ColumnType,
    column: &str,
) -> Result<CqlValue, Refusal> {
    CqlValue::parse(literal, declared, column).map_err(Refusal::invalid)
}

/// A stable identifier of sixteen bytes for `seed`, in the form a `uuid` column carries one.
///
/// DERIVED, not drawn: the same seed always names the same identifier, which is what a node id
/// a driver caches and a schema version it compares need — and what lets a table's id be read
/// off its name instead of stored beside it. The derivation and the UUID layout are the tree's
/// one shared reading of both ([`::service_common::stable_uuid_bytes`], a maintained digest
/// with the maintained `uuid` crate's version and variant bits), so nothing is mixed or masked
/// here.
#[must_use]
pub fn derived_uuid(seed: &str) -> [u8; 16] {
    ::service_common::stable_uuid_bytes(&[seed])
}

/// The socket one Region's data plane answers on, and the handles that keep it open.
pub struct CqlPlane {
    /// The `host:port` the core says the socket is dialable at — the address a Cassandra
    /// client of this machine opens its connection to.
    authority: String,
    /// Every address this plane is PUBLISHED at, as the register of the planes this emulator
    /// serves in process holds them: the socket's own, and the endpoint a client composes for
    /// the Region ([`CQL_PORT`]).
    published: Vec<String>,
    /// The socket itself. Never read: it is held because dropping it closes the port.
    _listener: ResourceListener,
    /// The record that resolves this address for an in-process client opening a connection to
    /// it. Never read: it is held because dropping it withdraws the address.
    _dialable: Option<::service_common::dialable_data_planes::OpenedPlanes>,
}

/// Written by hand rather than derived: a core listener handle carries no `Debug`, and what is
/// diagnosable about a plane is where it answers.
impl ::std::fmt::Debug for CqlPlane {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("CqlPlane")
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl CqlPlane {
    /// The `host:port` a client reaches this Region's data plane at.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }

    /// Every address this plane is published at ([`Self::published`]).
    #[must_use]
    pub fn published_addresses(&self) -> &[String] {
        &self.published
    }
}

/// The `host:port` the data plane of `region` answers on, or `None` while no call has opened
/// it.
#[must_use]
pub fn cql_plane_authority(
    store: &crate::state::ComAmazonawsKeyspacesKeyspacesserviceState,
    region: &str,
) -> Option<String> {
    store
        .cql_plane(region)
        .map(|plane| plane.authority().to_string())
}

/// Every address the data plane of `region` is PUBLISHED at, and nothing for a Region whose
/// plane no call has opened.
#[must_use]
pub fn cql_plane_published_addresses(
    store: &crate::state::ComAmazonawsKeyspacesKeyspacesserviceState,
    region: &str,
) -> Vec<String> {
    store
        .cql_plane(region)
        .map(|plane| plane.published_addresses().to_vec())
        .unwrap_or_default()
}

/// The `host:port` the data plane of `region` answers on, OPENING its socket on first use, or
/// `None` when this engine vends no listener surface or the core could not bind — in which
/// case this deployment serves no data plane, which is the honest report of one that could not
/// be opened.
///
/// Idempotent and it disturbs no connection: the first socket a Region is given is kept, so a
/// client may hold the address for as long as the store lives. The store guard is taken and
/// released around the bind rather than held across it, because a lock held across an await
/// would make this future non-`Send`, and the caller opens the plane with no guard of its own
/// held.
pub async fn ensure_cql_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<crate::state::ComAmazonawsKeyspacesKeyspacesserviceState>,
    region: &str,
) -> Option<String> {
    if let Some(open) = state.lock().cql_plane(region) {
        return Some(open.authority().to_string());
    }
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let identities =
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine);
    let handler = Arc::new(session::CqlEndpoint {
        executor: execute::Executor {
            keyspaces: state.clone(),
            node: NodeIdentity {
                // Minted once per Region, so the node a driver caches keeps its identity for
                // as long as the plane answers.
                host_id: derived_uuid(&format!("keyspaces-cql-node/{region}")),
                address: ::std::net::IpAddr::V4(::std::net::Ipv4Addr::LOCALHOST),
                data_centre: region.to_string(),
            },
        },
        // The core's own TLS server, lent to this plaintext socket so the TLS half of the
        // endpoint is terminated by the core rather than here. An emulator that could prepare
        // none serves the connections made in the clear alone.
        upgrader: listeners.tls_upgrader().ok(),
        identities,
    });
    let served =
        ::service_common::dialable_data_planes::served_in_process(Arc::clone(&handler), None);
    let listening = ::service_common::dialable_data_planes::SharedHandler(Arc::clone(&handler));
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host driving this emulator in process may hand a
    // request — leaves this call without an address instead of taking the request down with
    // it.
    let opened = ::tokio::spawn(async move { listeners.tcp_plaintext(listening).await.ok() }).await;
    let listener = opened.ok().flatten()?;
    let authority = ::service_common::data_plane_addressing::listener_authority(&listener);
    // The addresses this plane is reached at, recorded so a client of this emulator that can
    // open no host socket — the code of a function this emulator runs — is served by the very
    // handler the socket's connections are: the socket's own authority, and the endpoint a
    // Cassandra client composes for the Region, which carries the protocol's own port
    // ([`CQL_PORT`]).
    let published = ::service_common::data_plane_addressing::host_port_authority(
        &::service_common::data_plane_addressing::service_endpoint_host(ENDPOINT_PREFIX, region),
        CQL_PORT,
    );
    let serving = vec![authority.clone(), published];
    let registered = ::service_common::dialable_data_planes::DialablePlanes::of(engine)
        .map(|planes| planes.opening(serving.clone(), SIGNING_NAME, &served));
    let mut store = state.lock();
    // Another call may have opened one while this one was binding; keep the first, so the
    // address a client holds never changes under it. Dropping the loser closes its own port.
    if let Some(open) = store.cql_plane(region) {
        return Some(open.authority().to_string());
    }
    store.open_cql_plane(
        region,
        CqlPlane {
            authority: authority.clone(),
            published: serving,
            _listener: listener,
            _dialable: registered,
        },
    );
    drop(store);
    Some(authority)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a derived identifier is the same for the same seed, different for a different
    /// one, and a well-formed version 4 UUID either way.
    #[test]
    fn a_derived_identifier_is_stable_and_well_formed() {
        let seeds = ["shop/orders", "shop/readings", "", "us-east-1"];
        let mut seen: Vec<[u8; 16]> = Vec::new();
        for seed in seeds {
            let derived = derived_uuid(seed);
            assert_eq!(
                derived,
                derived_uuid(seed),
                "case {seed:?}: the same seed must derive the same identifier"
            );
            assert_eq!(
                derived[6] & 0xF0,
                0x40,
                "case {seed:?}: expected the version 4 nibble, got {:#x}",
                derived[6]
            );
            assert_eq!(
                derived[8] & 0xC0,
                0x80,
                "case {seed:?}: expected the RFC 4122 variant, got {:#x}",
                derived[8]
            );
            assert!(
                !seen.contains(&derived),
                "case {seed:?}: expected an identifier of its own, got one already derived"
            );
            seen.push(derived);
        }
    }

    /// RULE: the refusal of a statement naming a table its keyspace does not have carries the
    /// fixed text and the two names the statement wrote, whatever they are.
    #[test]
    fn an_absent_table_is_refused_by_the_names_the_statement_wrote() {
        let rows: &[(&str, &str, &str)] = &[
            ("shop", "later_tbl", "unconfigured table shop.later_tbl"),
            ("ks_1", "present_tbl", "unconfigured table ks_1.present_tbl"),
            ("MyKs", "MyTable", "unconfigured table MyKs.MyTable"),
        ];
        for (keyspace, table, expected) in rows {
            let refusal = Refusal::unconfigured(keyspace, table);
            assert_eq!(
                refusal.code,
                protocol::error_code::INVALID,
                "case ({keyspace:?}, {table:?}): expected the invalid-query code, got {}",
                refusal.code
            );
            assert_eq!(
                refusal.message, *expected,
                "case ({keyspace:?}, {table:?}): expected {expected:?}, got {:?}",
                refusal.message
            );
        }
    }
}
