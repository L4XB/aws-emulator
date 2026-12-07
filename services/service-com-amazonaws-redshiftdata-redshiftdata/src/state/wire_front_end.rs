// SPDX-License-Identifier: CC0-1.0

//! The warehouse's database as a NATIVE SQL session reads and writes it: the
//! seam a second front end onto one database is served through.
//!
//! A provisioned Amazon Redshift cluster has ONE database per cluster, and the
//! Data API and a direct connection to the cluster's published endpoint are two
//! FRONT ENDS onto that same database: a schema, a table and a row created over
//! one of them exist for the other. So the database a statement submitted here
//! runs on ([`super::Database`]) is the database the cluster's endpoint serves,
//! and this module is how the service that owns that endpoint reaches it —
//! without a second engine, a second catalogue of schemas or a second catalogue
//! of principals anywhere.
//!
//! What crosses the seam is a SESSION on that database, named by the connection
//! it is ([`WarehouseDatabase::with_connection`]): inside it the caller runs
//! statements on the database's own connection, reads and writes the catalogue
//! the database holds beside its pages — its schemas, its principals and the
//! storage each of its tables declared — and reads the columns of its relations.
//! The caller words the statements and the refusals, because the DIALECT of a
//! front end is that front end's; what this module owns is that both front ends
//! address one store.
//!
//! The transaction a native session opens is the database's own
//! ([`super::transactions`]): it runs on a connection of its own over a copy of
//! the committed database, so what it writes reaches no other session until it
//! commits, and a commit over work another connection committed first is refused
//! — the same isolation a Data API session gets, because it is the same
//! mechanism. A connection that GOES AWAY with one open has it rolled back
//! ([`WarehouseDatabase::connection_closed`]).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use ::service_common::sql_wire_planes::catalog_views;
use ::service_common::sql_wire_planes::sql_engine::{
    self, EngineError, EngineErrorKind, EngineView, ResultSet, Statements,
};

use super::database_principals::{self, DatabaseCatalog, Principals, PrincipalStatement};
use super::table_distribution;
use super::table_owners;
use super::warehouse_statements::StorageAttributes;
use super::{
    redshift_sql, transactions, ComAmazonawsRedshiftdataRedshiftdataState, ConnectionScope,
    ConnectionTarget, Database, DatabaseHandle, ExecutionFailure,
};

/// ONE database of ONE data warehouse, as a native front end addresses it.
///
/// Holds the STORE and the names, never the database: every session resolves the
/// database again, so a warehouse whose databases a restore replaced is served
/// by the restored ones and an idle database is not held open by a front end
/// that is not using it.
#[derive(Clone)]
pub struct WarehouseDatabase {
    state: ::engine::ServiceState<ComAmazonawsRedshiftdataRedshiftdataState>,
    target: ConnectionTarget,
    database: String,
}

/// Written by hand rather than derived: a handle on the store has no rendering
/// of its own, and what identifies this is the database it names.
impl std::fmt::Debug for WarehouseDatabase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WarehouseDatabase")
            .field("target", &self.target)
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl WarehouseDatabase {
    /// The database `database` of the provisioned cluster `cluster_identifier`,
    /// as the Data API addresses it — the same (warehouse, database) pair a
    /// statement submitted against that cluster carries.
    ///
    /// `None` when this emulator's engine vends no Data API store, and then the
    /// caller has no database to serve rather than a second one of its own.
    #[must_use]
    pub fn for_cluster<Eng: Send + Sync + 'static>(
        engine: &Eng,
        cluster_identifier: &str,
        database: &str,
    ) -> Option<Self> {
        Some(Self {
            state: super::service_state(engine)?,
            target: ConnectionTarget::Cluster(cluster_identifier.to_string()),
            database: database.to_string(),
        })
    }

    /// The database this addresses, as the warehouse names it.
    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    /// Run `body` against this database as the connection `connection`, with
    /// that connection's open transaction installed.
    ///
    /// ONE lock on the database for the whole of `body`, so a statement, the
    /// catalogue steps it needs and the catalogue it changes are one step as far
    /// as every other session is concerned. The server functions a session's
    /// statements may call are registered on the connection first
    /// ([`sql_engine::install_server_functions`]), because they answer from the
    /// CALLING session's own view and the store cannot know it.
    ///
    /// BLOCKING: the engine is synchronous, so a caller on an async runtime
    /// calls this from the blocking pool.
    pub fn with_connection<R>(
        &self,
        connection: &str,
        body: impl FnOnce(&WireSession<'_>) -> R,
    ) -> Result<R, EngineError> {
        let handle = self.reserve()?;
        let mut database = handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let scope = native_scope(connection);
        transactions::activate(&mut database, &scope);
        let answered = {
            let server_view = Arc::new(Mutex::new(EngineView::default()));
            let installed =
                sql_engine::install_server_functions(&database.connection, &server_view);
            let session = WireSession {
                database: RefCell::new(&mut database),
                scope: scope.clone(),
                server_view: Arc::clone(&server_view),
                changed: Cell::new(false),
            };
            let answered = installed.map(|()| (body(&session), session.changed.get()));
            // The functions stay registered on the connection after this hold
            // ends, so what they answer from is EMPTIED here: nothing of one
            // session's own view — its user, its settings, the row id its insert
            // minted — is readable by a statement another front end of this
            // database runs next.
            *server_view
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = EngineView::default();
            answered
        };
        transactions::deactivate(&mut database, &scope);
        let (answered, changed) = answered?;
        // What the session COMMITTED to the database, which is what a
        // transaction that opened earlier cannot land over: the same account the
        // Data API's own submissions keep, so one front end's writes are visible
        // to the other's transactions exactly as its own are. A session inside a
        // transaction has committed nothing until that transaction does.
        if changed && !transactions::holds_open_transaction(&database, &scope) {
            database.committed_writes = database.committed_writes.saturating_add(1);
        }
        Ok(answered)
    }

    /// Open a transaction for the connection `connection`: a connection of its
    /// own over a copy of the committed database, taken now.
    ///
    /// The database is left as it is BETWEEN statements — the committed
    /// connection installed on it and the transaction's own held on its entry —
    /// which is the invariant every other caller of this module's transactions
    /// keeps, and what [`Self::with_connection`] swaps around a statement.
    pub fn open_transaction(&self, connection: &str) -> Result<(), EngineError> {
        let handle = self.reserve()?;
        let mut database = handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let scope = native_scope(connection);
        let opened = transactions::open(&mut database, &scope).map_err(refusal);
        transactions::deactivate(&mut database, &scope);
        opened
    }

    /// End the transaction the connection `connection` has open, committing or
    /// rolling back what it did.
    pub fn close_transaction(&self, connection: &str, commit: bool) -> Result<(), EngineError> {
        let handle = self.reserve()?;
        let mut database = handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let scope = native_scope(connection);
        // The transaction's own connection is installed for the close and the
        // committed one put back by it, which is the invariant every other
        // caller of this module's transactions keeps.
        transactions::activate(&mut database, &scope);
        let closed = transactions::close(&mut database, &scope, commit);
        transactions::deactivate(&mut database, &scope);
        closed.map_err(refusal)
    }

    /// Whether the connection `connection` has a transaction open on this
    /// database.
    #[must_use]
    pub fn holds_transaction(&self, connection: &str) -> bool {
        let Some(handle) = self.opened() else {
            return false;
        };
        let database = handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        transactions::holds_open_transaction(&database, &native_scope(connection))
    }

    /// The connection `connection` is GONE: a transaction it never ended is
    /// rolled back, which is what closing a connection with one open does.
    ///
    /// Only a database this emulator already holds open is touched: a connection
    /// that never ran a statement left nothing behind, so nothing is opened to
    /// look.
    pub fn connection_closed(&self, connection: &str) {
        let Some(handle) = self.opened() else {
            return;
        };
        let mut database = handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        transactions::retire_connection(&mut database, connection);
    }

    /// Record that this database holds the USER `name`, which the warehouse's
    /// control plane has just created.
    ///
    /// The one way a database user reaches the database: the control plane of a
    /// warehouse is what creates one — a cluster's admin user comes with the
    /// cluster, and `GetClusterCredentials$AutoCreate` "creates a new database
    /// user" — and the database's own catalog of users is what every front end of
    /// it then reports. Asking again for a user the database already holds
    /// changes nothing.
    pub fn record_user(&self, name: &str, superuser: bool) {
        let Ok(handle) = self.reserve() else {
            return;
        };
        handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .principals
            .record_user(name, superuser);
    }

    /// Resolve this database, opening it on first use — the same reservation a
    /// submitted statement makes, so the two front ends are served by one engine
    /// and using it keeps it from being closed as idle.
    fn reserve(&self) -> Result<DatabaseHandle, EngineError> {
        let mut store = self.state.lock();
        store
            .reserve_database(&self.target, &self.database)
            // The place in the database's queue is dropped at once: what
            // serialises the statements of this database is its own lock, and a
            // native session queues behind nothing.
            .map(|(handle, _pid, _slot)| handle)
            .map_err(|unavailable| {
                EngineError::new(
                    EngineErrorKind::Internal,
                    match unavailable {
                        super::NoDatabase::EngineUnavailable(message) => message,
                        super::NoDatabase::TooManyOpen(limit) => format!(
                            "this emulator holds the {limit} databases it serves at once, so this \
                             database could not be opened"
                        ),
                    },
                )
            })
    }

    /// This database as this emulator ALREADY holds it open, and `None` when no
    /// statement has opened it.
    fn opened(&self) -> Option<DatabaseHandle> {
        self.state.lock().open_database(&self.target, &self.database)
    }
}

/// The connection one native session IS, as the database's own machinery names
/// it.
///
/// A session OUTLIVES each of its statements — which is what makes a transaction
/// it opens stay open — so the scope is a session's, and the temporary relations
/// and locks it carries are its front end's to keep.
fn native_scope(connection: &str) -> ConnectionScope {
    ConnectionScope::new(
        connection.to_string(),
        true,
        BTreeSet::new(),
        Vec::new(),
        0,
    )
}

/// How a refusal of the database's own machinery reaches a wire that reports a
/// class beside the sentence.
///
/// The engine's own verdict keeps its class ([`sql_engine::classify`]), so the
/// front end words it as its product words that class. A bound this emulator
/// reached and a catalogue refusal carry their own sentences; the ONE refusal the
/// warehouse makes of a transaction — a commit over work another connection
/// committed first — is the class a wire reports a serialization failure under.
fn refusal(failure: ExecutionFailure) -> EngineError {
    match failure {
        ExecutionFailure::Engine(error) => sql_engine::classify(error),
        ExecutionFailure::Bound(message) => {
            EngineError::new(EngineErrorKind::LimitExceeded, message)
        }
        ExecutionFailure::Warehouse(message)
            if message == transactions::CONCURRENT_TRANSACTION_MESSAGE =>
        {
            EngineError::new(EngineErrorKind::SerializationFailure, message)
        }
        ExecutionFailure::Catalogue(message) | ExecutionFailure::Warehouse(message) => {
            EngineError::new(EngineErrorKind::DataError, message)
        }
    }
}

/// ONE native session's hold on the warehouse's database.
///
/// Everything a front end needs of the database while it serves one statement,
/// and nothing else: the connection the statement runs on, the catalogue the
/// database holds beside its pages, and the columns of the relations it holds.
pub struct WireSession<'a> {
    /// The database itself. Behind a cell, because running a statement needs
    /// only a shared borrow of its connection while changing its catalogue needs
    /// an exclusive one, and both happen inside one session.
    database: RefCell<&'a mut Database>,
    /// The connection this session is, which its transaction belongs to.
    scope: ConnectionScope,
    /// What the server functions registered on the connection answer from: the
    /// CALLING session's own view, refreshed before each statement.
    server_view: Arc<Mutex<EngineView>>,
    /// Whether this session CHANGED the database, which is what a transaction
    /// that opened earlier cannot land over.
    changed: Cell<bool>,
}

impl Statements for WireSession<'_> {
    /// Run one statement on the database's own connection.
    ///
    /// The session's view is published to the server functions first, so
    /// `version()`, `current_user()` and `current_setting()` answer for THIS
    /// session rather than for whatever ran last.
    fn execute_as(&self, view: &mut EngineView, sql: &str) -> Result<ResultSet, EngineError> {
        *self
            .server_view
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = view.clone();
        let mut database = self.database.borrow_mut();
        sql_engine::execute_on(&mut database.connection, view, sql)
    }
}

impl WireSession<'_> {
    /// Record that this session CHANGED the database rather than only reading
    /// it.
    ///
    /// Called by the front end for a statement the engine answered with a COUNT
    /// rather than with a result set, and for a catalogue step that really
    /// happened — the same rule a submitted statement is accounted under. A
    /// READ, and a statement the engine refused, changed nothing and must not
    /// count as committed work: the count is what a transaction that opened
    /// earlier cannot land over.
    pub fn note_changed(&self) {
        self.changed.set(true);
    }

    /// Record the creating SESSION's user as the owner of every relation this
    /// database now holds that no creator was recorded for.
    ///
    /// Called after a statement that CHANGED the database, exactly as a
    /// submitted statement's execution does ([`table_owners`]): the user whose
    /// statement made a relation is the relation's owner, which the system
    /// catalog reports and the engine keeps no account of — so a table created
    /// through one front end is owned by the session that created it rather than
    /// by whoever reads it next.
    pub fn attribute_created(&self, user: &str) {
        let mut database = self.database.borrow_mut();
        let super::Database {
            connection, owners, ..
        } = &mut **database;
        table_owners::attribute_created(connection, owners, user);
    }

    /// The schemas this database holds.
    #[must_use]
    pub fn schemas(&self) -> redshift_sql::SchemaSet {
        self.database.borrow().schemas.clone()
    }

    /// Whether it holds a schema of this name.
    #[must_use]
    pub fn holds_schema(&self, name: &str) -> bool {
        redshift_sql::holds_schema(&self.database.borrow().schemas, name)
    }

    /// How many schemas it holds, which is what the bound the DATABASE is held
    /// to is read against ([`super::MAX_SCHEMAS_PER_DATABASE`]).
    #[must_use]
    pub fn schema_count(&self) -> usize {
        self.database.borrow().schemas.len()
    }

    /// Add a schema to its catalogue.
    pub fn add_schema(&self, name: &str) {
        self.database
            .borrow_mut()
            .schemas
            .insert(name.to_string());
    }

    /// Take a schema out of its catalogue, with the privileges granted on it and
    /// on the relations it held: a schema created again under the same name is a
    /// new schema.
    pub fn remove_schema(&self, name: &str) {
        let mut database = self.database.borrow_mut();
        database
            .schemas
            .retain(|schema| !schema.eq_ignore_ascii_case(name));
        database.principals.forget_schema(name);
    }

    /// The PRINCIPALS it holds: its groups, their members and the privileges
    /// granted to each.
    #[must_use]
    pub fn principals(&self) -> Principals {
        self.database.borrow().principals.clone()
    }

    /// Apply one statement about those principals.
    pub fn apply_principal(
        &self,
        statement: &PrincipalStatement,
        catalog: &dyn DatabaseCatalog,
    ) -> Result<(), database_principals::PrincipalRefusal> {
        self.database
            .borrow_mut()
            .principals
            .apply(statement, catalog)
    }

    /// What the `CREATE TABLE` that made the table `schema`.`table` declared
    /// about how this warehouse stores it.
    #[must_use]
    pub fn declared_storage(&self, schema: &str, table: &str) -> Option<StorageAttributes> {
        self.database
            .borrow()
            .distribution
            .declared(schema, table)
            .cloned()
    }

    /// Record what a `CREATE TABLE` just declared about how its table is stored,
    /// having first dropped the records of the relations this database no longer
    /// holds — so a name created again is reported from the declaration that
    /// created it.
    pub fn record_storage(&self, declared: StorageAttributes) {
        let held = self.relation_keys();
        let mut database = self.database.borrow_mut();
        database.distribution.retain_relations(&held);
        database.distribution.record(declared);
    }

    /// The keys the database's own relations are recorded under
    /// ([`table_distribution::relation_key`]).
    fn relation_keys(&self) -> BTreeSet<String> {
        self.declared_columns()
            .iter()
            .map(|column| {
                table_distribution::relation_key(&column.table_schema, &column.table_name)
            })
            .collect()
    }

    /// The columns of every relation this database holds, as the engine's own
    /// catalog declares them.
    ///
    /// The ONE reading a front end builds its catalogue views from, answering
    /// exactly the rows [`catalog_views::declared_columns`] answers. It is read
    /// HERE rather than through that function because this store's engine is
    /// confined differently: its authorizer refuses every `PRAGMA`, and the
    /// shared reading resolves a relation's columns through the engine's schema
    /// pragmas — so on this connection it would answer nothing at all. This
    /// reads them the way this store's own system catalog does
    /// ([`declared_columns_of`]), which is the reading every other view of this
    /// database is built from.
    #[must_use]
    pub fn declared_columns(&self) -> Vec<catalog_views::DeclaredColumn> {
        let mut database = self.database.borrow_mut();
        // Under the same per-statement bound the statements of this session run
        // under, because the walk is engine work whose size the database's own
        // contents decide.
        sql_engine::under_statement_bound(
            &mut database.connection,
            |connection, ()| declared_columns_of(connection),
            (),
        )
        .unwrap_or_default()
    }

    /// The connection this session is.
    #[must_use]
    pub fn connection(&self) -> &str {
        self.scope.key()
    }
}

/// `BASE TABLE` / `VIEW`, as the standard catalog view's `table_type` classifies
/// a relation of each kind.
const BASE_TABLE: &str = "BASE TABLE";
const VIEW: &str = "VIEW";

/// The columns of every relation `connection`'s database holds.
///
/// The relations and their columns come from the ENGINE's own catalog, and what
/// each column DECLARES — its default and whether it admits a null — from the
/// statement that created the relation, parsed as this dialect: the same reading
/// the system catalog of this service is built from
/// ([`super::column_origins::declared_columns`]), so the two cannot disagree. A
/// relation the engine cannot prepare a read of declares no column.
fn declared_columns_of(
    connection: &rusqlite::Connection,
) -> Vec<catalog_views::DeclaredColumn> {
    let Ok(mut listing) = connection.prepare(
        "SELECT name, type, sql FROM sqlite_master WHERE type IN ('table', 'view') \
         AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'pg\\_temp\\_%' ESCAPE '\\' ORDER BY name",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = listing.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    }) else {
        return Vec::new();
    };
    let held: Vec<(String, String, Option<String>)> = rows.filter_map(Result::ok).collect();
    drop(listing);
    let mut declared: Vec<catalog_views::DeclaredColumn> = Vec::new();
    for (name, kind, definition) in held {
        let (schema, table) = super::split_relation(&name);
        let columns = super::column_origins::declared_columns(definition.as_deref());
        let quoted = name.replace('"', "\"\"");
        let Ok(probe) = connection.prepare(&format!("SELECT * FROM \"{quoted}\" LIMIT 0")) else {
            continue;
        };
        for (index, column) in probe.columns().enumerate() {
            let read = columns.get(&column.name().to_ascii_lowercase());
            declared.push(catalog_views::DeclaredColumn {
                table_schema: schema.to_string(),
                table_name: table.to_string(),
                table_type: if kind == "view" { VIEW } else { BASE_TABLE }.to_string(),
                column_name: column.name().to_string(),
                ordinal_position: i64::try_from(index.saturating_add(1)).unwrap_or(i64::MAX),
                column_default: read.and_then(|read| read.column_default.clone()),
                not_null: read.is_some_and(|read| !read.nullable),
                declared_type: column
                    .decl_type()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
            });
        }
    }
    declared
}
