// SPDX-License-Identifier: CC0-1.0

//! The SQL a session on a cluster's endpoint speaks: AMAZON REDSHIFT's dialect,
//! over the cluster's OWN database.
//!
//! A client that connects to `Cluster$Endpoint` writes Redshift SQL — a
//! `CREATE TABLE` carrying the storage attributes of this warehouse
//! (`DISTSTYLE`, `DISTKEY`, `SORTKEY`, `ENCODE`), a `::` cast, a
//! schema-qualified name, a `LOCK`, a transaction control the warehouse answers
//! with a warning — and reads the catalogue the warehouse publishes
//! (`PG_TABLE_DEF`). The engine it runs on is a different SQL engine, so those
//! statements are READ as this dialect before it sees them.
//!
//! WHICH DATABASE it runs them on is the point of this module. A provisioned
//! cluster has ONE database, and the Redshift Data API and a session on this
//! endpoint are two FRONT ENDS onto it: a schema, a table and a row created over
//! either exist for the other. So a statement of this endpoint runs on the
//! cluster's database as the Data API holds it
//! (`::service_com_amazonaws_redshiftdata_redshiftdata::state::wire_front_end`)
//! — its pages, its catalogue of schemas, its principals and the storage each of
//! its tables declared are all that store's, not a second copy here — and the
//! transaction a session opens is that database's own, so what one session
//! writes reaches another only when it commits.
//!
//! Neither is the READING of a statement written here. The Data API runs the
//! same dialect, and its reading of it is this emulator's one statement of what
//! a Redshift statement means
//! (`::service_com_amazonaws_redshiftdata_redshiftdata::state::redshift_sql`):
//! this module CALLS it, and does what the reading asks for over the cluster's
//! database. A statement no reading applies to goes to the engine exactly as the
//! client wrote it, and what the engine answers — its rows, its counts and its
//! own error messages — is what the client is told.
//!
//! What this module adds is the half that belongs to the ENDPOINT rather than to
//! the dialect or to the store:
//!
//! * the temporary relations this endpoint's connection holds, which no other
//!   front end of the database can resolve ([`Catalogue`]), and who OWNS each
//!   schema a session of this endpoint created — the one fact a privilege check
//!   needs that no front end of this database records. A transaction a session
//!   opens runs on a COPY of the committed database, which carries none of the
//!   session's temporary relations, so a statement inside one does not resolve a
//!   temporary relation created before the `BEGIN`; carrying them into a
//!   transaction's copy is the owning store's to do and is left to its own
//!   issue;
//! * what a session may REACH, decided against the principals the database holds
//!   — its groups, their members and the privileges granted to each: a
//!   credential the control plane scoped to a database group
//!   (`GetClusterCredentials$DbGroups`) holds exactly what that group was
//!   granted, and a session that holds nothing is refused as this warehouse
//!   refuses it ([`ClusterSql::refused_access`]). Two privileges of that
//!   catalogue are READ by that check — `USAGE` on the schema a statement names,
//!   which gates every statement, and `SELECT` on the relation a read names. The
//!   privileges a WRITE needs on its target (`INSERT`, `UPDATE`, `DELETE`) are
//!   recorded by the `GRANT` that granted them and not yet read by this check:
//!   which relation of a statement is written and which is only read is a
//!   reading of the statement this module does not do yet, and claiming it with
//!   a cruder one would refuse writes the warehouse admits. That half is left to
//!   its own issue;
//! * `PG_TABLE_DEF`, the view a Redshift client reads a table's columns out of,
//!   and `SVV_TABLE_INFO`, the one it reads a table's own storage out of, both
//!   materialised from the database's own catalog
//!   ([`::service_common::sql_wire_planes::catalog_views`], the one reading of
//!   that catalog) immediately before a statement that references them runs,
//!   beside the DISTRIBUTION and SORT KEY each table declared, which the engine
//!   is handed the table without;
//! * the sentence `version()` answers, which names Amazon Redshift and the
//!   engine build this service publishes;
//! * the identifier `CURRENT_NAMESPACE` answers, which is the namespace holding
//!   this cluster's data as its control-plane record publishes it;
//! * the `SQLSTATE` a refused statement is reported under, which for this
//!   warehouse is not always the class a PostgreSQL server would use.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, PoisonError};

use ::service_com_amazonaws_redshiftdata_redshiftdata::state::warehouse_statements;
use ::service_com_amazonaws_redshiftdata_redshiftdata::state::wire_front_end::{
    WarehouseDatabase, WireSession,
};
use ::service_com_amazonaws_redshiftdata_redshiftdata::state::{
    database_principals, join_planning, query_plan, redshift_sql, table_distribution, warehouse,
    TempRelations, MAX_SCHEMAS_PER_DATABASE,
};
use ::service_common::sql_wire_planes::catalog_views;
use ::service_common::sql_wire_planes::session::{command_tag, Answer};
use ::service_common::sql_wire_planes::sql_engine::{
    Cell, Column, DatabaseEngine, EngineError, EngineErrorKind, EngineView, ResultSet, Statements,
};
use ::service_common::sql_wire_planes::{DialectReading, LoginRefusal, Refusal, SqlDialect};

use database_principals::{PrincipalStatement, Principals};
use redshift_sql::{SchemaSet, Translated};

/// The view a Redshift client reads a table's columns out of, by the name a
/// statement references it under.
///
/// Source: the Amazon Redshift *System catalog tables* reference — "PG_TABLE_DEF
/// … stores information about table columns" — whose columns are the ones
/// [`materialise_table_def`] declares.
const TABLE_DEF_VIEW: &str = "pg_table_def";

/// The view a Redshift client reads a TABLE's own storage out of, by the name a
/// statement references it under.
///
/// Source: the Amazon Redshift *System views* reference — "SVV_TABLE_INFO …
/// shows summary information for tables in the database" — whose columns are
/// the ones [`materialise_table_info`] declares.
const TABLE_INFO_VIEW: &str = "svv_table_info";

/// The schema prefix this endpoint's engine holds the temporary relations of its
/// connection under.
///
/// Every session on the endpoint shares one engine for the database, so the
/// temporary relations of this endpoint are held under one prefix, spelled after
/// the schema PostgreSQL names a session's temporary relations with (`pg_temp`),
/// and the catalogue views leave a relation held under it out of the database's
/// own catalogue.
const TEMPORARY_PREFIX: &str = "pg_temp_endpoint";

/// How many temporary relations the connection behind one endpoint may hold.
///
/// A client creates them one statement at a time, so the set is bounded like
/// every other thing a caller can multiply; one past this is refused rather
/// than reported as created. The schemas the DATABASE holds are bounded by the
/// store that holds it ([`MAX_SCHEMAS_PER_DATABASE`]), so both front ends of one
/// database are held to one bound.
const MAX_TEMPORARY_RELATIONS: usize = 64;

/// The sentence a Redshift backend reports for itself, which is what `version()`
/// answers.
///
/// Source: the Amazon Redshift Database Developer Guide, "Amazon Redshift and
/// PostgreSQL" — Amazon Redshift is based on PostgreSQL 8.0.2, and its
/// `version()` reports that PostgreSQL version, the platform it was built on and
/// then the Amazon Redshift engine build. The PostgreSQL version is the one the
/// endpoint publishes as `server_version`
/// ([`super::CLUSTER_SERVER_VERSION`]) and the build is the engine build a
/// cluster of its engine version is RUNNING
/// ([`crate::state::PUBLISHED_ENGINE_FULL_VERSION`] — the same build a snapshot
/// of such a cluster reports as its `EngineFullVersion`), so the sentence cannot
/// disagree with either.
fn redshift_version_sentence(server_version: &str) -> String {
    format!(
        "PostgreSQL {server_version} on i686-pc-linux-gnu, compiled by GCC gcc (GCC) 3.4.2 \
         20041017 (Red Hat 3.4.2-6.fc3), Redshift {}",
        crate::state::PUBLISHED_ENGINE_FULL_VERSION
    )
}

/// The catalogue the ENDPOINT holds beside the database's own: the temporary
/// relations its connection holds, and who owns each schema a session of it
/// created.
///
/// Everything else a statement is resolved against — the schemas the database
/// holds, its principals and the storage each of its tables declared — belongs
/// to the DATABASE and lives in the store that holds it
/// ([`WarehouseDatabase`]), because the Data API resolves a statement against
/// the same facts. What is left here is what belongs to this endpoint alone.
#[derive(Debug, Default)]
struct Catalogue {
    /// Who OWNS each schema a session of this endpoint created, by the schema's
    /// folded name: the session user that created it. "The owner of this schema
    /// is the issuer of the CREATE SCHEMA command" (the Amazon Redshift `CREATE
    /// SCHEMA` reference), and an owner holds every privilege on what it owns —
    /// which is what a privilege check asks before it reads a grant at all. A
    /// schema created through another front end of the database records no owner,
    /// and a session then holds on it exactly what was GRANTED to it.
    owners: BTreeMap<String, String>,
    /// The temporary relations the endpoint's connection holds, as the caller
    /// named them.
    temporary: BTreeSet<String>,
}

/// The dialect of one cluster's engine: Amazon Redshift's.
#[derive(Debug, Default)]
pub struct ClusterSql {
    catalogue: Mutex<Catalogue>,
    /// The cluster this endpoint belongs to, read back for the facts a session's
    /// AUTHORIZATION needs: who the cluster's admin user is, which database
    /// users it holds, and which groups a session's credential joined it to
    /// (`GetClusterCredentials$DbGroups`). `None` for a dialect standing on its
    /// own, which then decides a statement on its own catalogue alone.
    cluster: Option<super::ClusterLookup>,
    /// The cluster's own DATABASE: the one store both this endpoint and the Data
    /// API run the cluster's statements on. `None` for a dialect standing on its
    /// own, which then runs nothing.
    database: Option<WarehouseDatabase>,
}

/// What the cluster's database declares about its relations' columns: what the
/// dialect plans a statement's joins against, and the width a value written into
/// a character column is held to
/// ([`redshift_sql::translate`]).
///
/// Read through the one reading of that database's catalog
/// ([`WireSession::declared_columns`]), and read at most once per statement: the
/// first column a planning asks about reads the whole catalog, and a statement
/// whose joins need no planning reads none of it.
struct EndpointColumns<'a, 'session> {
    /// The session whose database's catalog answers.
    session: &'a WireSession<'session>,
    /// The columns of each relation, by the ENGINE name the relation is held
    /// under, in the order the relation declares them and each with the type its
    /// declaration carries, once the catalog has been read.
    declared: RefCell<Option<RelationColumns>>,
}

/// The columns of every relation one cluster's database holds, by the ENGINE
/// name the relation is held under.
type RelationColumns = HashMap<String, Vec<(String, String)>>;

impl<'a, 'session> EndpointColumns<'a, 'session> {
    /// Read the declarations of the relations this cluster's database holds.
    fn of(session: &'a WireSession<'session>) -> Self {
        Self {
            session,
            declared: RefCell::new(None),
        }
    }

    /// The columns of every relation, read off the catalog unless it has already
    /// been read.
    fn read(&self) {
        if self.declared.borrow().is_some() {
            return;
        }
        // A catalog that could not be read makes no claim about any column's
        // type, so nothing is planned and nothing is constrained: a statement
        // whose join the dialect cannot plan runs exactly as the client wrote
        // it.
        let declared = self.session.declared_columns();
        let mut held: RelationColumns = HashMap::new();
        for column in declared {
            // The name the ENGINE holds the relation under, which is what a
            // statement's relations have been resolved to by the time its joins
            // are planned: a table of a schema is held under its qualified name
            // and one of the default schema under its own.
            let relation = if column.table_schema == DEFAULT_SCHEMA {
                column.table_name.clone()
            } else {
                format!("{}.{}", column.table_schema, column.table_name)
            };
            held.entry(relation.to_ascii_lowercase())
                .or_default()
                .push((column.column_name.clone(), column.declared_type.clone()));
        }
        *self.declared.borrow_mut() = Some(held);
    }
}

impl join_planning::DeclaredColumns for EndpointColumns<'_, '_> {
    fn is_integer(&self, table: &str, column: &str) -> bool {
        self.read();
        let relation = table.to_ascii_lowercase();
        self.declared.borrow().as_ref().is_some_and(|held| {
            held.get(&relation).is_some_and(|columns| {
                columns.iter().any(|(held, declared)| {
                    held.eq_ignore_ascii_case(column)
                        && join_planning::declares_integer(declared)
                })
            })
        })
    }

    fn declared_columns(&self, table: &str) -> Vec<(String, String)> {
        self.read();
        let relation = table.to_ascii_lowercase();
        self.declared
            .borrow()
            .as_ref()
            .and_then(|held| held.get(&relation).cloned())
            .unwrap_or_default()
    }
}

/// The schema a relation of no schema of its own is in, which the catalog
/// reading reports for it.
const DEFAULT_SCHEMA: &str = "public";

impl ClusterSql {
    /// The dialect of a cluster whose database holds nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The dialect of the cluster `lookup` names, whose control-plane record is
    /// what a session's authorization is decided against, serving the cluster's
    /// own database `database` — the one store the Data API runs that cluster's
    /// statements on, so both front ends address one set of tables.
    #[must_use]
    pub fn for_cluster(lookup: super::ClusterLookup, database: Option<WarehouseDatabase>) -> Self {
        Self {
            catalogue: Mutex::new(Catalogue::default()),
            cluster: Some(lookup),
            database,
        }
    }

    /// The cluster's ADMIN user, which is the one account of this database that
    /// every privilege check lets through: `MasterUsername` is "the user name
    /// associated with the admin user account for the cluster", and a Redshift
    /// superuser "can … bypass all permission checks" (the Amazon Redshift
    /// *Superusers* reference).
    fn admin_user(&self) -> Option<String> {
        self.cluster
            .as_ref()
            .and_then(|lookup| lookup.with_cluster(|stored| stored.cluster.master_username.clone()))
            .flatten()
    }

    /// The identifier of the NAMESPACE holding this cluster's data, which is
    /// what the leader-node context function `CURRENT_NAMESPACE` answers for a
    /// statement of this endpoint.
    ///
    /// The identifier is the control plane's: it is the token the cluster's
    /// `ClusterNamespaceArn` ends with, read back off the stored cluster so that
    /// a session reading it and a `DescribeClusters` publishing it cannot
    /// disagree. `None` for a dialect standing on its own and for a cluster this
    /// endpoint could not read, and the function then answers NULL.
    fn namespace(&self) -> Option<String> {
        self.cluster
            .as_ref()
            .and_then(|lookup| {
                lookup.with_cluster(|stored| stored.cluster.cluster_namespace_arn.clone())
            })
            .flatten()
            .as_deref()
            .and_then(warehouse::arn_resource_id)
    }

    /// The DATABASE USERS the cluster behind this endpoint holds, and `None`
    /// where that cluster could not be read at all.
    ///
    /// The users are the control plane's: the admin user the create named and
    /// every user a connection presenting an auto-create credential added
    /// ([`Self::create_database_user`], `StoredCluster::database_users`). A
    /// statement that puts a user in a group is resolved against them, so a
    /// membership for a user this database does not hold is refused rather than
    /// recorded.
    fn database_users(&self) -> Option<BTreeSet<String>> {
        self.cluster
            .as_ref()?
            .with_cluster(|stored| stored.database_users.keys().cloned().collect())
    }

    /// Every database user a statement of this endpoint may NAME: the ones the
    /// cluster's control plane holds ([`Self::database_users`]) and the ones the
    /// database's own catalogue of principals holds, which is where a `CREATE
    /// USER` submitted over either front end records one.
    ///
    /// `None` where the cluster could not be read at all, which is the one case
    /// nothing is decided from: a membership is then recorded as the statement
    /// asked, rather than refused against a list this dialect does not have.
    fn resolvable_users(&self, held: &Principals) -> Option<BTreeSet<String>> {
        let mut users = self.database_users()?;
        users.extend(held.users().into_iter().map(|user| user.name));
        Some(users)
    }

    /// Create the database user `name` on this cluster, which the connection
    /// presenting an auto-create credential for it is what does.
    ///
    /// `GetClusterCredentials$AutoCreate` is "create a database user with the
    /// name specified for the user named in DbUser if one does not exist", and
    /// the mint itself creates none: a credential for a user the database holds
    /// none of leaves the mint successful and makes the CONNECTION fail, so the
    /// create belongs to the connection that succeeds. The user is recorded in
    /// both places one database user is held: the cluster's own record of its
    /// users, which a statement about a group is resolved against, and the
    /// database's catalog of users, which is what a client reads `PG_USER` for.
    /// It is a user of the database and not its admin account, so it is no
    /// superuser, and it joins only PUBLIC — the groups a credential names are
    /// the SESSION's ([`StoredCluster::session_groups`]), not the user's.
    ///
    /// A cluster whose database holds as many users as this emulator serves
    /// creates none, and the session then runs as an identity the database holds
    /// no user for.
    fn create_database_user(&self, name: &str) {
        if name.is_empty() {
            return;
        }
        let created = self.cluster.as_ref().and_then(|lookup| {
            lookup.with_cluster_mut(|stored| {
                (
                    stored.create_database_user(name, &[]),
                    stored
                        .cluster
                        .cluster_identifier
                        .clone()
                        .unwrap_or_default(),
                )
            })
        });
        let Some((created, cluster_identifier)) = created else {
            return;
        };
        match created {
            crate::state::DatabaseUserCreation::Created => {}
            // The database already holds this user, so there is nothing to
            // create: "if one does not exist" is the whole of what the create
            // does.
            crate::state::DatabaseUserCreation::AlreadyPresent => return,
            crate::state::DatabaseUserCreation::QuotaExceeded => {
                ::tracing::warn!(
                    db_user = %name,
                    "{}",
                    crate::state::database_user_quota_message(&cluster_identifier)
                );
                return;
            }
        }
        // The cluster's own database, reached with the control-plane store
        // released: recording the user there takes the locks of the store that
        // holds the database.
        if let Some(database) = self.database.as_ref() {
            database.record_user(name, false);
        }
    }

    /// The groups the session running as `user` belongs to: the ones the
    /// cluster's control plane holds it in or its credential joined it to
    /// ([`StoredCluster::session_groups`]), and the ones a statement of this
    /// endpoint put it in ([`Principals::groups_of`]).
    ///
    /// Every spelling of the one database user is asked for, because a session
    /// runs under the name its credential logs on with while a statement of this
    /// endpoint names the user as the control plane holds it
    /// (`crate::state::database_user_spellings`).
    fn session_groups(&self, user: &str, held: &Principals) -> BTreeSet<String> {
        let mut joined = self
            .cluster
            .as_ref()
            .and_then(|lookup| lookup.with_cluster(|stored| stored.session_groups(user)))
            .unwrap_or_default();
        for spelling in crate::state::database_user_spellings(user) {
            joined.extend(held.groups_of(&spelling));
        }
        joined
    }

    /// The refusal a statement meets because the session running it may not
    /// reach the schema — or the relation — it names, and `None` for a
    /// statement every name in it is allowed to reach.
    ///
    /// The rule is the one a PostgreSQL-derived warehouse enforces: a session
    /// reaches a relation of a schema only when it holds `USAGE` on that schema
    /// ("grants the ability to access objects in the schema"), and reads one
    /// only when it holds `SELECT` on the relation — unless it OWNS the schema,
    /// or is the cluster's admin user. The names are the relations the statement
    /// itself references, read off the parsed statement
    /// ([`redshift_sql::referenced_relations`]) and never off its text.
    ///
    /// A name whose schema this database does not hold is left alone: the
    /// engine is what reports a relation that is not there, and it says so in
    /// its own words. The privileges a WRITE needs on the relation it writes are
    /// recorded but not read here, for the reason this module's header states.
    fn refused_access(
        &self,
        statement: &str,
        held: &Catalogue,
        schemas: &SchemaSet,
        principals: &Principals,
        user: &str,
    ) -> Option<EngineError> {
        if user.is_empty() || self.admin_user().is_some_and(|admin| admin == user) {
            return None;
        }
        let reads_only = redshift_sql::reads_only(statement);
        // The one database user this session runs as, under every spelling it is
        // known by, so a privilege granted to the user as the control plane
        // holds it reaches the session that logged on with its credential.
        let users = crate::state::database_user_spellings(user);
        let mut groups: Option<BTreeSet<String>> = None;
        for referenced in redshift_sql::referenced_relations(statement) {
            let parts: Vec<String> = referenced.split('.').map(str::to_string).collect();
            let [schema, _] = parts.as_slice() else {
                continue;
            };
            if schema.eq_ignore_ascii_case(DEFAULT_SCHEMA)
                || schema.eq_ignore_ascii_case(catalog_views::INFORMATION_SCHEMA)
                || !redshift_sql::holds_schema(schemas, schema)
            {
                continue;
            }
            if held
                .owners
                .get(&schema.to_ascii_lowercase())
                .is_some_and(|owner| users.iter().any(|spelling| spelling == owner))
            {
                continue;
            }
            let joined = groups.get_or_insert_with(|| self.session_groups(user, principals));
            if !principals.may_use_schema(schema, &users, joined) {
                return Some(EngineError::new(
                    EngineErrorKind::InsufficientPrivilege,
                    format!("permission denied for schema {schema}"),
                ));
            }
            if reads_only && !principals.may_read_relation(schema, &parts, &users, joined) {
                return Some(EngineError::new(
                    EngineErrorKind::InsufficientPrivilege,
                    format!(
                        "permission denied for relation {}",
                        parts.last().cloned().unwrap_or_default()
                    ),
                ));
            }
        }
        None
    }

    /// Read one statement against the cluster's database, which this session
    /// holds.
    ///
    /// Everything the reading needs of that database — its catalogue of schemas,
    /// its principals, the columns of its relations and the engine the statement
    /// runs on — is `session`'s, so the statement, the catalogue views it needs
    /// and the catalogue it changes are one step as far as every other front end
    /// of the same database is concerned.
    fn read_on(
        &self,
        statement: &str,
        session: &WireSession<'_>,
        view: &mut EngineView,
    ) -> Reading {
        let mut held = self.catalogue.lock().unwrap_or_else(PoisonError::into_inner);
        let schemas = session.schemas();
        let principals = session.principals();
        // What the session may reach is decided BEFORE the statement is read as
        // anything else: a statement that names a schema this session holds no
        // privilege on is refused rather than run.
        if let Some(refused) =
            self.refused_access(statement, &held, &schemas, &principals, &view.user)
        {
            return Reading::Answered(DialectReading::Refused(refused));
        }
        if let Err(error) = prepare_catalogue(statement, session, view) {
            return Reading::Answered(DialectReading::Refused(error));
        }
        // The leader-node context function this endpoint's statements may read:
        // the identifier of the namespace holding this cluster's data, bound
        // before the statement runs for the same reason the session's own facts
        // are — the warehouse is the control plane's and the store this database
        // lives in cannot answer for it.
        if let Err(error) = session.bind_namespace(self.namespace().as_deref()) {
            return Reading::Answered(DialectReading::Refused(error));
        }
        // `EXPLAIN` asks what the engine WILL do rather than for it to be done,
        // so the statement it names is planned and the plan answered — nothing
        // of it is run.
        if let Some(explained) = redshift_sql::explained(statement) {
            let translated = {
                let temporary = TempRelations::held_by(TEMPORARY_PREFIX, &held.temporary);
                redshift_sql::translate(
                    &explained,
                    &schemas,
                    &temporary,
                    &EndpointColumns::of(session),
                )
            };
            return Reading::Answered(self.explain(&explained, translated, session, view));
        }
        let translated = {
            let temporary = TempRelations::held_by(TEMPORARY_PREFIX, &held.temporary);
            redshift_sql::translate(
                statement,
                &schemas,
                &temporary,
                &EndpointColumns::of(session),
            )
        };
        match translated {
            // A `CREATE TABLE` of this dialect carries the storage attributes of
            // this warehouse, and the reading above took them off the statement
            // the engine runs: they are recorded once the table is really there,
            // because the catalogue this warehouse publishes is what reports
            // them and the engine keeps no account of them.
            Translated::Run(sql) => {
                let ran = run_on_the_database(session, view, statement, &sql);
                if matches!(&ran, Reading::Answered(DialectReading::Answered(_))) {
                    if let Some(attributes) = warehouse_statements::storage_attributes(statement) {
                        session.record_storage(attributes);
                    }
                }
                ran
            }
            // A temporary relation belongs to the connection that created it, so
            // the name the caller gave it is recorded here: the next statement
            // of this endpoint resolves it to the relation the engine really
            // holds.
            Translated::RunCreatingTemp { sql, relation } => {
                if held.temporary.len() >= MAX_TEMPORARY_RELATIONS {
                    return Reading::Answered(DialectReading::Refused(EngineError::new(
                        EngineErrorKind::LimitExceeded,
                        format!(
                            "this connection may hold at most {MAX_TEMPORARY_RELATIONS} \
                             temporary relations at once"
                        ),
                    )));
                }
                held.temporary.insert(relation.to_ascii_lowercase());
                run_on_the_database(session, view, statement, &sql)
            }
            Translated::CreateSchema {
                name,
                if_not_exists,
            } => Reading::Answered(create_schema(
                &mut held,
                session,
                &name,
                if_not_exists,
                &view.user,
            )),
            Translated::DropSchema {
                names,
                if_exists,
                cascade,
            } => Reading::Answered(drop_schemas(
                &mut held, session, view, &names, if_exists, cascade,
            )),
            // "LOCK … Restricts access to a database table": a session on this
            // endpoint runs its transaction on its OWN copy of the database, so
            // no other session's statement can see or change what this one
            // writes for the whole of its transaction, and the access the
            // statement restricts is already restricted. The tables it names are
            // RESOLVED all the same — a `LOCK` on a table that is not there is an
            // error on the real service too — so the statement is reported as
            // taken only when they are.
            Translated::Lock { tables, .. } => {
                Reading::Answered(match resolve_relations(session, view, &tables) {
                    Ok(()) => DialectReading::Answered(answered("LOCK TABLE")),
                    Err(error) => DialectReading::Refused(error),
                })
            }
            // A database is a database of the WAREHOUSE, and this endpoint is
            // the endpoint of ONE of them: the database the cluster was created
            // with ([`DatabaseFacts::master_database_name`]). Nothing here can
            // add another, so nothing here claims to.
            Translated::CreateDatabase { name } => {
                Reading::Answered(DialectReading::Refused(EngineError::new(
                    EngineErrorKind::FeatureNotSupported,
                    format!(
                        "database \"{name}\" cannot be created on this connection: this endpoint \
                         serves the database the cluster was created with"
                    ),
                )))
            }
            // And nothing here can take a database away either, for the same
            // reason: the databases of the warehouse are the warehouse's.
            Translated::DropDatabase { names, .. } => {
                Reading::Answered(DialectReading::Refused(EngineError::new(
                    EngineErrorKind::FeatureNotSupported,
                    format!(
                        "database \"{}\" cannot be dropped on this connection: this endpoint \
                         serves the database the cluster was created with",
                        names.first().cloned().unwrap_or_default()
                    ),
                )))
            }
            // A statement naming a TYPE this warehouse does not define names no
            // type at all, so there is nothing to run: it is refused with the
            // sentence the warehouse refuses it with.
            Translated::Refused(message) => Reading::Answered(DialectReading::Refused(
                EngineError::new(EngineErrorKind::UndefinedType, message),
            )),
            // The controls of a transaction act on the database's own
            // connections, so they are carried out once this session's hold on
            // the database is released ([`ClusterSql::transaction`]).
            Translated::Transaction(control) => Reading::Transaction(control),
            // The statements of the warehouse's own vocabulary. They are the
            // Data API's to run — that is where this emulator's loads, exports,
            // external schemas, session parameters and compression analyses
            // live — so a session on this endpoint is told so rather than
            // answered as though one had happened.
            Translated::Warehouse(statement) => {
                Reading::Answered(DialectReading::Refused(EngineError::new(
                    EngineErrorKind::FeatureNotSupported,
                    format!(
                        "{} is not served on a session of this cluster's endpoint; submit it \
                         through the Amazon Redshift Data API",
                        warehouse_statement_verb(&statement)
                    ),
                )))
            }
            // A group, its members, the privileges granted to one, or an account
            // of the database itself: the database's own catalogue of principals,
            // which every front end of that database shares and a privilege check
            // reads.
            Translated::Principal(statement) => Reading::Answered(apply_principal(
                session,
                &schemas,
                view,
                &statement,
                self.resolvable_users(&principals),
            )),
        }
    }

    /// Carry out one transaction control on the cluster's database.
    ///
    /// "BEGIN … There is no effect on any transaction that is already in
    /// progress", and a `COMMIT` or `ROLLBACK` outside a transaction is likewise
    /// answered with a warning rather than an error — so a control with nothing
    /// to do reports the statement as run, where the engine would refuse it.
    fn transaction(
        &self,
        database: &WarehouseDatabase,
        connection: &str,
        control: redshift_sql::TransactionControl,
    ) -> DialectReading {
        let verb = control.as_sql();
        if control.opens() == database.holds_transaction(connection) {
            return DialectReading::Answered(answered(verb));
        }
        let carried = if control.opens() {
            database.open_transaction(connection)
        } else {
            database.close_transaction(connection, control.commits())
        };
        match carried {
            Ok(()) => DialectReading::Answered(answered(verb)),
            Err(error) => DialectReading::Refused(error),
        }
    }

    /// The `QUERY PLAN` this endpoint answers an `EXPLAIN` of `statement` with:
    /// the steps its engine STATES for that statement, named in the warehouse's
    /// plan vocabulary, with each join carrying how the rows it needs are moved
    /// between the slices the relations are spread over
    /// ([`query_plan`]).
    ///
    /// Nothing of the statement is run — "EXPLAIN … shows the execution plan for
    /// a query statement without running the query" — so the plan is read off
    /// the engine's own statement of what it will do and the warehouse's record
    /// of how each relation is stored, which is what decides the redistribution a
    /// cluster's planner reports.
    ///
    /// A statement this endpoint's engine does not RUN has no plan to state, so
    /// the `EXPLAIN` of one is refused rather than answered with a plan nothing
    /// stands behind, and so is one whose plan would pass the bounds a plan of
    /// this endpoint is held to ([`query_plan::MAX_PLAN_STEPS`]).
    fn explain(
        &self,
        statement: &str,
        translated: Translated,
        session: &WireSession<'_>,
        view: &mut EngineView,
    ) -> DialectReading {
        let Translated::Run(sql) = translated else {
            return DialectReading::Refused(EngineError::new(
                EngineErrorKind::FeatureNotSupported,
                format!(
                    "the plan of \"{statement}\" cannot be shown: EXPLAIN shows the plan of a \
                     statement this endpoint's engine runs"
                ),
            ));
        };
        let stated = match session.execute_as(view, &format!("EXPLAIN QUERY PLAN {sql}")) {
            Ok(stated) => stated,
            Err(error) => return DialectReading::Refused(error),
        };
        // The engine reports one row per step, the last column of which says
        // what that step does.
        let details: Vec<String> = stated
            .rows
            .iter()
            .filter_map(|row| match row.last() {
                Some(Cell::Text(detail)) => Some(detail.clone()),
                _ => None,
            })
            .collect();
        let steps = query_plan::steps(&details);
        let joins = query_plan::StatementJoins::of(&sql);
        // How each relation the plan scans is SPREAD, as the database's record of
        // its declared storage has it.
        let spreads = spreads_of(session, &query_plan::scanned_relations(&steps, &joins));
        let Some(mut lines) = query_plan::query_plan(&steps, &joins, &|relation| {
            spreads
                .get(relation)
                .cloned()
                .unwrap_or(query_plan::Spread::Auto)
        }) else {
            return DialectReading::Refused(EngineError::new(
                EngineErrorKind::LimitExceeded,
                format!(
                    "the plan of a statement reading more than {} relations is not shown on a \
                     session of this endpoint",
                    query_plan::MAX_PLAN_STEPS
                ),
            ));
        };
        // A statement that reads no relation produces its rows without
        // scanning anything, which is the one node such a plan has.
        if lines.is_empty() {
            lines.push("XN Result".to_string());
        }
        DialectReading::Answered(Answer {
            verb: "EXPLAIN".to_string(),
            result: ResultSet {
                columns: vec![Column {
                    name: query_plan::PLAN_COLUMN.to_string(),
                    declared_type: Some("text".to_string()),
                }],
                rows: lines.into_iter().map(|line| vec![Cell::Text(line)]).collect(),
                affected: 0,
                last_insert_id: 0,
            },
        })
    }
}

/// How each of `relations` is SPREAD, as the database's record of their declared
/// storage has it ([`WireSession::declared_storage`]).
fn spreads_of(
    session: &WireSession<'_>,
    relations: &[String],
) -> BTreeMap<String, query_plan::Spread> {
    relations
        .iter()
        .map(|relation| {
            let (schema, table) = relation
                .split_once('.')
                .unwrap_or((DEFAULT_SCHEMA, relation.as_str()));
            let declared = session.declared_storage(schema, table);
            (
                relation.clone(),
                query_plan::Spread::of(declared.as_ref()),
            )
        })
        .collect()
}

/// What one reading of a statement came to: an answer, or the one thing that
/// cannot be done while the database is held — a transaction control, which acts
/// on the database's own connections and so takes that lock itself.
enum Reading {
    /// What the session is told.
    Answered(DialectReading),
    /// A transaction control to carry out once the database is released.
    Transaction(redshift_sql::TransactionControl),
}

/// The CONNECTION one session of this endpoint is, as the cluster's database
/// names it.
///
/// Every session on the endpoint is given a connection id of its own
/// ([`EngineView::connection_id`]), and the transaction a session opens and the
/// temporary relations it creates belong to that connection and to no other.
fn session_connection(view: &EngineView) -> String {
    format!("{TEMPORARY_PREFIX}-{}", view.connection_id)
}

/// The answer a statement the database RAN is reported as: the tag the wire
/// reports it under, and the rows or the counts it produced.
///
/// The row id belongs to the statement that minted one: a server reports it for
/// an insert and zero for everything else.
fn answer_of(statement: &str, result: ResultSet) -> Answer {
    let verb = command_tag(statement);
    let last_insert_id = if verb.starts_with("INSERT") || verb.starts_with("REPLACE") {
        result.last_insert_id
    } else {
        0
    };
    if result.columns.is_empty() {
        return Answer {
            verb,
            result: ResultSet {
                affected: result.affected,
                last_insert_id,
                ..ResultSet::default()
            },
        };
    }
    Answer { verb, result }
}

/// Run `sql` on the cluster's database and report what it answered.
///
/// A statement the engine answered with a COUNT rather than with a result set is
/// what CHANGED the database, which is the same rule a statement submitted
/// through the other front end is accounted under: a read changed nothing, and
/// neither did a statement the engine refused.
fn run_on_the_database(
    session: &WireSession<'_>,
    view: &mut EngineView,
    statement: &str,
    sql: &str,
) -> Reading {
    Reading::Answered(match session.execute_as(view, sql) {
        Ok(result) => {
            if result.columns.is_empty() {
                session.note_changed();
                // The creator of a relation this statement made is its OWNER,
                // which the system catalog reports and the engine keeps no
                // account of: recorded on the database, so a relation created
                // through this front end is owned by the session that created it
                // whichever front end reads it back.
                session.attribute_created(&view.user);
            }
            DialectReading::Answered(answer_of(statement, result))
        }
        Err(error) => DialectReading::Refused(error),
    })
}

impl SqlDialect for ClusterSql {
    fn read(
        &self,
        statement: &str,
        _engine: &DatabaseEngine,
        view: &mut EngineView,
    ) -> DialectReading {
        // The database this endpoint serves is the CLUSTER's own, held by the
        // service that runs its statements: an endpoint with none to reach
        // serves no statement, rather than answering out of a second database of
        // its own that no other front end can see.
        let Some(database) = self.database.as_ref() else {
            return DialectReading::Refused(EngineError::new(
                EngineErrorKind::FeatureNotSupported,
                "this cluster's database is not reachable from this emulator".to_string(),
            ));
        };
        let connection = session_connection(view);
        let read = database.with_connection(&connection, |session| {
            self.read_on(statement, session, view)
        });
        match read {
            Ok(Reading::Answered(reading)) => reading,
            // The controls of a transaction act on the database's own
            // connections, so they are carried out with the database released.
            Ok(Reading::Transaction(control)) => {
                self.transaction(database, &connection, control)
            }
            Err(error) => DialectReading::Refused(error),
        }
    }

    /// The transaction a session of this endpoint opens is the CLUSTER
    /// DATABASE's own, held by the store that holds that database — so the
    /// controls of it are read here and carried out there, and what one session
    /// writes inside one reaches another only when it commits.
    fn runs_transaction_control(&self) -> bool {
        true
    }

    /// A session that went away with a transaction open has it rolled back,
    /// where the database that holds it can do so.
    fn session_ended(&self, view: &EngineView) {
        if let Some(database) = self.database.as_ref() {
            database.connection_closed(&session_connection(view));
        }
    }

    fn version_sentence(&self, server_version: &str) -> Option<String> {
        Some(redshift_version_sentence(server_version))
    }

    /// Amazon Redshift reports a row it REFUSED in the internal-error class
    /// (`XX000`, its "Invalid operation"), not in the integrity classes a
    /// PostgreSQL server uses for them: a client that branches on the SQLSTATE
    /// of a refused insert reads `XX000` from a cluster. Every other class —
    /// the syntax error, the undefined relation, the cancelled statement — is
    /// the one PostgreSQL's own appendix names, so the wire's mapping stands.
    ///
    /// A refusal the warehouse has its OWN sentence and error number for is
    /// reported as the warehouse reports it ([`refused_row`]).
    fn refusal(&self, error: &EngineError) -> Option<Refusal> {
        match error.kind {
            EngineErrorKind::NotNullViolation => Some(refused_row(
                NULL_INTO_NOT_NULL_CODE,
                null_into_not_null_message(&error.message),
            )),
            EngineErrorKind::CheckViolation
            | EngineErrorKind::UniqueViolation
            | EngineErrorKind::ForeignKeyViolation
            | EngineErrorKind::DataError => Some(Refusal {
                sqlstate: INVALID_OPERATION_SQLSTATE,
                message: error.message.clone(),
                detail: None,
            }),
            // The two classes the warehouse has its own sentence for, which it
            // takes from PostgreSQL: what the engine behind this endpoint wrote
            // is its own, and the client is told what Amazon Redshift says.
            EngineErrorKind::Syntax | EngineErrorKind::UndefinedObject => {
                warehouse_sentence(&error.message).map(|(sqlstate, message)| Refusal {
                    sqlstate,
                    message,
                    detail: None,
                })
            }
            _ => None,
        }
    }

    /// The database user a credential this cluster's control plane minted logs
    /// on as.
    ///
    /// `GetClusterCredentials` "returns the database user name prefixed with
    /// `IAM:` if `AutoCreate` is `False` or `IAMA:` if `AutoCreate` is `True`"
    /// (`smithy_query(query="doc", operation="GetClusterCredentials")`): the
    /// `IAMA:` prefix says the user is CREATED on the way in, and the user it
    /// creates is that identity's own database user — the one under the plain
    /// `IAM:` prefix. So a session that logs on with an auto-created credential
    /// runs as that user, which is what the engine's session functions answer
    /// and what a `GRANT` to it names. Every other login runs as the name it
    /// logged on under.
    ///
    /// This is also WHERE the user is created: the mint writes no user
    /// ("the command succeeds but the connection attempt will fail because the
    /// user doesn't exist in the database" is what `GetClusterCredentials$DbUser`
    /// states for a credential whose user the database holds none of), so the
    /// connection that presents an auto-create credential is the one that
    /// creates it. Called once per session, on an admitted login.
    fn session_user(&self, login: &str) -> String {
        match login.strip_prefix(super::AUTO_CREATED_DB_USER_PREFIX) {
            Some(name) => {
                self.create_database_user(name);
                format!(
                    "{}{name}",
                    ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX
                )
            }
            None => login.to_string(),
        }
    }

    /// A login with a TEMPORARY CREDENTIAL the control plane minted is an IAM
    /// authentication, and a cluster refuses one as that: the account it names
    /// is an IAM identity's database user, and what failed is the
    /// authentication of that identity rather than a password the database
    /// holds for an account of its own. Every other login — the cluster's admin
    /// user — is refused in the words the wire itself states, and so is every
    /// refusal that is not an authentication failure.
    fn login_refusal(&self, refusal: &LoginRefusal, user: &str) -> Option<(&'static str, String)> {
        if !matches!(refusal, LoginRefusal::AuthenticationFailed { .. })
            || !is_iam_database_user(user)
        {
            return None;
        }
        Some((
            IAM_AUTHENTICATION_SQLSTATE,
            format!("IAM authentication failed for user \"{user}\""),
        ))
    }
}

/// The `SQLSTATE` an IAM authentication failure is reported under:
/// `invalid_authorization_specification`, the class of a login the server will
/// not accept the identity of — as opposed to `invalid_password`, which is an
/// account whose password the database itself holds.
///
/// Source: the codes in PostgreSQL's "Appendix A. Error Codes", which Amazon
/// Redshift's wire carries.
const IAM_AUTHENTICATION_SQLSTATE: &str = "28000";

/// Whether a login name is the database user of an IAM identity, which is what
/// a credential minted by `GetClusterCredentials` or
/// `GetClusterCredentialsWithIAM` logs on as.
///
/// The prefixes are the ones those operations document for the user they report
/// ([`super::AUTO_CREATED_DB_USER_PREFIX`], and the identity and role prefixes
/// of the one mapping from an IAM identity to a database user).
fn is_iam_database_user(user: &str) -> bool {
    [
        super::AUTO_CREATED_DB_USER_PREFIX,
        ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX,
        ::service_common::redshift_database_users::IAM_ROLE_DB_USER_PREFIX,
    ]
    .iter()
    .any(|prefix| user.starts_with(prefix))
}

/// The `SQLSTATE` and the sentence Amazon Redshift reports a statement it could
/// not READ under, from what the engine behind this endpoint wrote for the same
/// refusal.
///
/// The re-wording itself lives in ONE place
/// (`::service_com_amazonaws_redshiftdata_redshiftdata::state::engine_messages`,
/// which the Data API reports a statement's failure from as well); this adds the
/// CLASS this wire carries beside the sentence.
///
/// Source for the classes: PostgreSQL's "Appendix A. Error Codes", whose wire
/// this warehouse speaks — a relation, a column, a function or an index the
/// database does not hold (`undefined_table`, `undefined_column`,
/// `undefined_function`, `undefined_object`), a relation a statement would
/// create a second of (`duplicate_table`), and a statement whose text it could
/// not read (`syntax_error`), which names the token it stopped at.
///
/// A condition this wire carries no class for is left as the engine wrote it
/// rather than re-worded into a sentence about something this emulator did not
/// read.
fn warehouse_sentence(engine_message: &str) -> Option<(&'static str, String)> {
    use ::service_com_amazonaws_redshiftdata_redshiftdata::state::engine_messages::{
        worded, Condition,
    };
    let (condition, sentence) = worded(engine_message);
    let sqlstate = match condition {
        Condition::UndefinedTable => "42P01",
        Condition::UndefinedColumn => "42703",
        Condition::UndefinedFunction => "42883",
        Condition::UndefinedIndex => "42704",
        Condition::Syntax => "42601",
        // "relation \"x\" already exists": PostgreSQL's `duplicate_table`.
        Condition::DuplicateTable => "42P07",
        Condition::Unworded => return None,
    };
    Some((sqlstate, sentence))
}

/// The `SQLSTATE` Amazon Redshift reports its own "Invalid operation" refusals
/// under: the internal-error class, which is the class a cluster answers a
/// refused row in rather than the integrity classes PostgreSQL uses.
const INVALID_OPERATION_SQLSTATE: &str = "XX000";

/// The Amazon Redshift error number for a null written into a column that does
/// not admit one.
///
/// Source: the error the warehouse reports for it — `Cannot insert a NULL value
/// into column <column>`, error 8007 of the internal errors its
/// `STL_ERROR`/detail block reports.
const NULL_INTO_NOT_NULL_CODE: i64 = 8007;

/// How Amazon Redshift reports a refusal of its own: the sentence as the
/// message, and the DETAIL block that carries the error number a client reads to
/// tell one internal-error refusal from another.
///
/// The block carries what can be stated about this refusal and nothing else: the
/// sentence, the number, and the stage the statement was in when it was refused.
fn refused_row(code: i64, message: String) -> Refusal {
    let detail = format!(
        "\n  -----------------------------------------------\n  \
         error:  {message}\n  code:      {code}\n  context:   query execution\n  \
         -----------------------------------------------\n"
    );
    Refusal {
        sqlstate: INVALID_OPERATION_SQLSTATE,
        message,
        detail: Some(detail),
    }
}

/// Amazon Redshift's sentence for a null written into a column that does not
/// admit one, which names the COLUMN the row was refused for.
///
/// The column is the one the engine named in its own message for the same
/// refusal (`NOT NULL constraint failed: <relation>.<column>`); a message that
/// does not name one at all is reported as the engine wrote it, because a
/// sentence naming a column this emulator did not read would be a worse answer
/// than the engine's own.
fn null_into_not_null_message(engine_message: &str) -> String {
    let column = engine_message
        .rsplit_once(':')
        .map(|(_, named)| named.trim())
        .and_then(|named| named.rsplit('.').next())
        .filter(|column| !column.is_empty() && !column.contains(' '));
    match column {
        Some(column) => format!("Cannot insert a NULL value into column {column}"),
        None => engine_message.to_string(),
    }
}

/// A statement the dialect carried out itself, reported under `verb`.
fn answered(verb: &str) -> Answer {
    Answer {
        verb: verb.to_string(),
        result: ResultSet::default(),
    }
}

/// `CREATE SCHEMA`: add a schema to the database's own catalogue.
///
/// The catalogue is what decides whether a qualified name reaches a schema's
/// table, so creating one is a real change to this database and not a statement
/// reported as run and then forgotten. The session that created it is recorded
/// as its OWNER — "the owner of this schema is the issuer of the CREATE SCHEMA
/// command" — which is what lets that session reach the schema's objects without
/// a grant.
fn create_schema(
    held: &mut Catalogue,
    session: &WireSession<'_>,
    name: &str,
    if_not_exists: bool,
    owner: &str,
) -> DialectReading {
    if session.holds_schema(name) {
        // "IF NOT EXISTS … the command makes no changes and returns a message
        // that the schema exists, rather than terminating with an error."
        if if_not_exists {
            return DialectReading::Answered(answered("CREATE SCHEMA"));
        }
        return DialectReading::Refused(EngineError::new(
            EngineErrorKind::DuplicateObject,
            format!("schema \"{name}\" already exists"),
        ));
    }
    if session.schema_count() >= MAX_SCHEMAS_PER_DATABASE {
        return DialectReading::Refused(EngineError::new(
            EngineErrorKind::LimitExceeded,
            format!(
                "schema limit exceeded: a database holds at most \
                 {MAX_SCHEMAS_PER_DATABASE} schemas"
            ),
        ));
    }
    session.add_schema(name);
    // The catalogue of the database is one schema richer, which is a change to
    // it: recorded only now, because every path out above refused and changed
    // nothing.
    session.note_changed();
    held.owners
        .insert(name.to_ascii_lowercase(), owner.to_string());
    DialectReading::Answered(answered("CREATE SCHEMA"))
}

/// `DROP SCHEMA`: remove schemas from the database's catalogue.
///
/// `CASCADE` drops the tables each schema holds with it, which is what makes the
/// schema's name reusable; the default `RESTRICT` refuses a schema that still
/// holds objects, so nothing is dropped silently.
fn drop_schemas(
    held: &mut Catalogue,
    session: &WireSession<'_>,
    view: &mut EngineView,
    names: &[String],
    if_exists: bool,
    cascade: bool,
) -> DialectReading {
    for name in names {
        if !session.holds_schema(name) {
            if if_exists {
                continue;
            }
            return DialectReading::Refused(EngineError::new(
                EngineErrorKind::UndefinedObject,
                format!("schema \"{name}\" does not exist"),
            ));
        }
        let objects = match schema_objects(session, view, name) {
            Ok(objects) => objects,
            Err(error) => return DialectReading::Refused(error),
        };
        if !objects.is_empty() && !cascade {
            return DialectReading::Refused(EngineError::new(
                EngineErrorKind::DataError,
                format!("cannot drop schema {name} because other objects depend on it"),
            ));
        }
        for (object, kind) in objects {
            let statement = match kind.as_str() {
                "view" => format!("DROP VIEW {}", quoted(&object)),
                _ => format!("DROP TABLE {}", quoted(&object)),
            };
            if let Err(error) = session.execute_as(view, &statement) {
                return DialectReading::Refused(error);
            }
            // The relation is gone, which is a change to the database — recorded
            // as each drop really happens, so a drop that then fails leaves the
            // ones before it accounted for.
            session.note_changed();
        }
        // The schema is gone, and so is everything that was true of it: who
        // owned it, and the privileges granted on it and on the relations it
        // held. A schema created under the same name later is a new schema.
        session.remove_schema(name);
        session.note_changed();
        held.owners.remove(&name.to_ascii_lowercase());
    }
    DialectReading::Answered(answered("DROP SCHEMA"))
}

/// One statement about the database's PRINCIPALS, applied to the catalogue that
/// holds them.
///
/// The relations a `GRANT` or a `REVOKE` names are RESOLVED against the engine
/// first — a privilege on a relation that is not there is one nothing could ever
/// read, and the real service refuses the statement for it — and the engine's
/// own message is what reports the name it does not hold.
fn apply_principal(
    session: &WireSession<'_>,
    schemas: &SchemaSet,
    view: &mut EngineView,
    statement: &PrincipalStatement,
    users: Option<BTreeSet<String>>,
) -> DialectReading {
    let named: Vec<String> = statement
        .named_relations()
        .iter()
        .map(|parts| redshift_sql::engine_table_name(parts, schemas))
        .collect();
    if let Err(error) = resolve_relations(session, view, &named) {
        return DialectReading::Refused(error);
    }
    let catalogue = DatabasePrincipals {
        schemas: schemas.clone(),
        users,
    };
    session.apply_principal(statement, &catalogue).map_or_else(
        |refusal| DialectReading::Refused(EngineError::new(refusal.kind, refusal.message)),
        |()| {
            // The catalogue of principals really changed, which a transaction
            // that opened earlier cannot land over; a REFUSED statement changed
            // nothing.
            session.note_changed();
            DialectReading::Answered(answered(statement.verb()))
        },
    )
}

/// What a statement about principals is resolved against: the schemas this
/// database holds, and the users it holds.
struct DatabasePrincipals {
    /// The schemas, as this endpoint's catalogue holds them.
    schemas: SchemaSet,
    /// The database users the cluster holds, and `None` where the cluster behind
    /// this endpoint could not be read at all — a membership is then recorded as
    /// the statement asked, rather than refused against a list this dialect does
    /// not have.
    users: Option<BTreeSet<String>>,
}

impl database_principals::DatabaseCatalog for DatabasePrincipals {
    fn holds_schema(&self, name: &str) -> bool {
        redshift_sql::holds_schema(&self.schemas, name)
    }

    fn holds_user(&self, name: &str) -> Option<bool> {
        let held = self.users.as_ref()?;
        // Every spelling of one database user names that user, which is the
        // cluster's own rule for the name a credential logs on under
        // (`crate::state::database_user_spellings`).
        Some(
            crate::state::database_user_spellings(name)
                .iter()
                .any(|spelling| {
                    held.iter().any(|user| user.eq_ignore_ascii_case(spelling))
                }),
        )
    }
}

/// The tables and views one schema holds, by engine name and kind: the objects
/// held under that schema's qualified prefix, read from the engine's own
/// catalog.
fn schema_objects(
    session: &WireSession<'_>,
    view: &mut EngineView,
    schema: &str,
) -> Result<Vec<(String, String)>, EngineError> {
    let listing = session.execute_as(
        view,
        &format!(
            "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') \
             AND instr(name, '.') > 0 AND substr(name, 1, instr(name, '.') - 1) = {}",
            literal(schema)
        ),
    )?;
    Ok(listing
        .rows
        .iter()
        .filter_map(|row| match (row.first(), row.get(1)) {
            (Some(Cell::Text(name)), Some(Cell::Text(kind))) => {
                Some((name.clone(), kind.clone()))
            }
            _ => None,
        })
        .collect())
}

/// Resolve the relations a statement names against the engine's own catalog,
/// answering the engine's own message for one it does not hold.
fn resolve_relations(
    session: &WireSession<'_>,
    view: &mut EngineView,
    relations: &[String],
) -> Result<(), EngineError> {
    for relation in relations {
        session.execute_as(view, &format!("SELECT 1 FROM {} LIMIT 0", quoted(relation)))?;
    }
    Ok(())
}

/// Put the catalogue views a statement REFERENCES on the engine before it runs:
/// the standard `information_schema` views and the warehouse's own
/// `PG_TABLE_DEF` and `SVV_TABLE_INFO`.
///
/// Rebuilt per statement, because the catalog has moved on since the last
/// statement read it. A statement that references none of them prepares nothing.
fn prepare_catalogue(
    statement: &str,
    session: &WireSession<'_>,
    view: &mut EngineView,
) -> Result<(), EngineError> {
    let relations = redshift_sql::referenced_relations(statement);
    if relations.is_empty() {
        return Ok(());
    }
    let standard = catalog_views::referenced(&relations);
    let references = |view: &str| {
        relations
            .iter()
            .any(|relation| relation.eq_ignore_ascii_case(view))
    };
    let wanted = !standard.is_empty() || references(TABLE_DEF_VIEW) || references(TABLE_INFO_VIEW);
    if !wanted {
        return Ok(());
    }
    // ONE reading of the database's catalog, which every view a statement
    // references is built from.
    let declared = session.declared_columns();
    if !standard.is_empty() {
        let catalog = view.database.clone();
        catalog_views::materialise_with(session, view, &catalog, &standard, &declared)?;
    }
    if references(TABLE_DEF_VIEW) {
        materialise_table_def(session, view, &declared)?;
    }
    if references(TABLE_INFO_VIEW) {
        materialise_table_info(session, view, &declared)?;
    }
    Ok(())
}

/// `PG_TABLE_DEF`: one row for each column of each table the database holds.
///
/// Every column of the view, and every column's type, is the one the Amazon
/// Redshift *System catalog tables* reference publishes for it: `schemaname`,
/// `tablename`, `column`, `type`, `encoding`, `distkey`, `sortkey` and
/// `notnull`. The rows are `declared`, the database's own catalog read once for
/// this statement, with each column's type under the name the warehouse reports
/// it by.
///
/// `distkey` and `sortkey` describe how a CLUSTER STORES the column, which the
/// `CREATE TABLE` that declared the table said and the engine keeps no account
/// of: they are reported from the record that create left on the database
/// ([`WireSession::declared_storage`]), so the keys a client declared are the
/// keys the catalogue reports — and a table that declared none reports none,
/// which is what a column of a table with no distribution or sort key has.
/// `encoding` is the compression of the column, and every column of this engine
/// is stored uncompressed ([`NO_COMPRESSION_ENCODING`]).
fn materialise_table_def(
    session: &WireSession<'_>,
    view: &mut EngineView,
    declared: &[catalog_views::DeclaredColumn],
) -> Result<(), EngineError> {
    let rows: Vec<String> = declared
        .iter()
        .map(|column| {
            let stored = session.declared_storage(&column.table_schema, &column.table_name);
            format!(
                "({}, {}, {}, {}, {}, {}, {}, {})",
                literal(&column.table_schema),
                literal(&column.table_name),
                literal(&column.column_name),
                literal(&column.full_data_type()),
                literal(NO_COMPRESSION_ENCODING),
                i64::from(table_distribution::reported_distkey(
                    stored.as_ref(),
                    &column.column_name
                )),
                table_distribution::reported_sortkey(stored.as_ref(), &column.column_name),
                i64::from(column.not_null),
            )
        })
        .collect();
    catalog_views::rebuild(
        session,
        view,
        TABLE_DEF_VIEW,
        "schemaname VARCHAR(128), tablename VARCHAR(128), \"column\" VARCHAR(128), type TEXT, \
         encoding CHARACTER(32), distkey BOOLEAN, sortkey INTEGER, \"notnull\" BOOLEAN",
        &rows,
    )
}

/// `SVV_TABLE_INFO`: one row for each TABLE the database holds, carrying how
/// this warehouse stores it.
///
/// The columns are the ones the Amazon Redshift *SVV_TABLE_INFO* reference
/// publishes that this endpoint can answer truthfully: the `database`, the
/// `schema` and the `table`, whether its columns are `encoded` (compressed), its
/// `diststyle`, the first column of its sort key (`sortkey1`) and how many
/// columns that key has (`sortkey_num`), the width of its widest `VARCHAR`
/// column (`max_varchar`) and how many rows it holds (`tbl_rows`).
///
/// The reference's remaining columns describe the BLOCKS a cluster's nodes hold
/// the table in — `size`, `pct_used`, `empty`, `unsorted`, `stats_off`, the skew
/// columns, `risk_event`, `vacuum_sort_benefit` — and the engine behind this
/// endpoint holds no blocks: they are not carried at all rather than filled in
/// with a guess, which is the rule the standard catalog views are built under
/// ([`catalog_views`]).
fn materialise_table_info(
    session: &WireSession<'_>,
    view: &mut EngineView,
    declared: &[catalog_views::DeclaredColumn],
) -> Result<(), EngineError> {
    let catalog = view.database.clone();
    let mut rows: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for column in declared {
        // A view declares columns but holds no storage of its own, so the
        // reference's "tables in the database" is the tables.
        if column.table_type != BASE_TABLE {
            continue;
        }
        let key = table_distribution::relation_key(&column.table_schema, &column.table_name);
        if !seen.insert(key.clone()) {
            continue;
        }
        let columns: Vec<&catalog_views::DeclaredColumn> = declared
            .iter()
            .filter(|held| {
                held.table_schema == column.table_schema && held.table_name == column.table_name
            })
            .collect();
        let widest = columns
            .iter()
            .filter(|held| held.data_type() == VARYING_CHARACTER_TYPE)
            .filter_map(|held| held.character_maximum_length())
            .max()
            .unwrap_or(0);
        let stored = session.declared_storage(&column.table_schema, &column.table_name);
        let held_rows = table_rows(
            session,
            view,
            &engine_relation_name(&column.table_schema, &column.table_name),
        )?;
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {}, {widest}, {held_rows})",
            literal(&catalog),
            literal(&column.table_schema),
            literal(&column.table_name),
            literal(NOT_ENCODED),
            literal(&table_distribution::reported_diststyle(stored.as_ref())),
            table_distribution::reported_sortkey1(stored.as_ref())
                .map_or_else(|| "NULL".to_string(), literal),
            table_distribution::reported_sortkey_num(stored.as_ref()),
        ));
    }
    catalog_views::rebuild(
        session,
        view,
        TABLE_INFO_VIEW,
        "database VARCHAR(128), schema VARCHAR(128), \"table\" VARCHAR(128), \
         encoded CHARACTER(3), diststyle VARCHAR(128), sortkey1 VARCHAR(128), \
         sortkey_num INTEGER, max_varchar INTEGER, tbl_rows BIGINT",
        &rows,
    )
}

/// How many rows the relation the engine holds as `relation` holds, which is
/// what `SVV_TABLE_INFO.tbl_rows` reports ("total number of rows in the table").
fn table_rows(
    session: &WireSession<'_>,
    view: &mut EngineView,
    relation: &str,
) -> Result<i64, EngineError> {
    let answered =
        session.execute_as(view, &format!("SELECT count(*) FROM {}", quoted(relation)))?;
    Ok(match answered.rows.first().and_then(|row| row.first()) {
        Some(Cell::Integer(count)) => *count,
        _ => 0,
    })
}

/// The name the ENGINE holds the relation `schema`.`table` under: a table of the
/// default schema under its own name, and one of any other schema under the
/// qualified name ([`redshift_sql::engine_table_name`] is the same reading, for
/// a name a statement wrote).
fn engine_relation_name(schema: &str, table: &str) -> String {
    if schema.eq_ignore_ascii_case(DEFAULT_SCHEMA) {
        return table.to_string();
    }
    format!("{schema}.{table}")
}

/// `SVV_TABLE_INFO.diststyle`, `sortkey1` and `sortkey_num` are what the
/// declaration said, read through the one statement of what each of those
/// columns reports ([`table_distribution`]).
///
/// What `SVV_TABLE_INFO.encoded` reports for a table none of whose columns are
/// compressed, which every table of this engine is
/// ([`NO_COMPRESSION_ENCODING`]).
const NOT_ENCODED: &str = "N";

/// How [`catalog_views::declared_columns`] classifies a relation that is a
/// TABLE, as the standard view's `table_type` spells it.
const BASE_TABLE: &str = "BASE TABLE";

/// The type whose declared length `SVV_TABLE_INFO.max_varchar` reports, under
/// the name the catalog reading reports it by
/// ([`catalog_views::canonical_type_name`]).
const VARYING_CHARACTER_TYPE: &str = "character varying";

/// What `PG_TABLE_DEF` reports as the compression encoding of a column that is
/// stored uncompressed, which every column of this engine is.
///
/// Source: the Amazon Redshift *Compression encodings* reference — `RAW` is "no
/// compression", and the catalog reports it as `none`.
const NO_COMPRESSION_ENCODING: &str = "none";

/// The verb a statement of the warehouse's own vocabulary is named by, for the
/// refusal that says where it is served.
fn warehouse_statement_verb(
    statement: &::service_com_amazonaws_redshiftdata_redshiftdata::state::warehouse_statements::WarehouseStatement,
) -> &'static str {
    use ::service_com_amazonaws_redshiftdata_redshiftdata::state::warehouse_statements::WarehouseStatement;
    match statement {
        WarehouseStatement::Copy(_) => "COPY",
        WarehouseStatement::Unload(_) => "UNLOAD",
        WarehouseStatement::CreateExternalSchema(_) => "CREATE EXTERNAL SCHEMA",
        WarehouseStatement::CreateExternalTable(_) => "CREATE EXTERNAL TABLE",
        WarehouseStatement::AnalyzeCompression(_) => "ANALYZE COMPRESSION",
        WarehouseStatement::Set { .. } => "SET",
        WarehouseStatement::Reset { .. } => "RESET",
        WarehouseStatement::Show { .. } => "SHOW",
    }
}

/// `name` as one quoted identifier: a name carrying the schema it is in has to
/// be, since unquoted it would address a schema the engine does not have.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// `text` as a SQL string literal.
fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence `version()` answers names the PostgreSQL version the
    /// endpoint publishes AND Amazon Redshift's own engine build, which is what
    /// a client reads to know which warehouse it is connected to.
    #[test]
    fn the_version_sentence_names_redshift_and_the_published_build() {
        let sentence = redshift_version_sentence(super::super::CLUSTER_SERVER_VERSION);
        assert!(
            sentence.contains("Redshift"),
            "case the version sentence: it must name Redshift, got {sentence:?}"
        );
        assert!(
            sentence.contains(crate::state::PUBLISHED_ENGINE_FULL_VERSION),
            "case the version sentence: it must carry the engine build a cluster runs {:?}, got \
             {sentence:?}",
            crate::state::PUBLISHED_ENGINE_FULL_VERSION
        );
        assert!(
            sentence.starts_with(&format!("PostgreSQL {}", super::super::CLUSTER_SERVER_VERSION)),
            "case the version sentence: it must open with the PostgreSQL version the endpoint \
             publishes, got {sentence:?}"
        );
    }

    /// A refused row is reported as Amazon Redshift reports it — its own
    /// sentence, its own error number in the detail block, and the
    /// internal-error class — and every other class is left to the wire's own
    /// mapping.
    #[test]
    fn a_refused_row_carries_the_warehouses_own_refusal() {
        let dialect = ClusterSql::new();
        for (case, kind, message, expected) in [
            (
                "a null into a NOT NULL column",
                EngineErrorKind::NotNullViolation,
                "NOT NULL constraint failed: orders.total",
                Some(("XX000", "Cannot insert a NULL value into column total", true)),
            ),
            (
                "a null the engine named no column for",
                EngineErrorKind::NotNullViolation,
                "the row was refused",
                Some(("XX000", "the row was refused", true)),
            ),
            (
                "a check violation",
                EngineErrorKind::CheckViolation,
                "CHECK constraint failed: positive",
                Some(("XX000", "CHECK constraint failed: positive", false)),
            ),
            (
                "a syntax error",
                EngineErrorKind::Syntax,
                "near \"SELCT\": syntax error",
                Some(("42601", "syntax error at or near \"SELCT\"", false)),
            ),
            (
                "an undefined relation",
                EngineErrorKind::UndefinedObject,
                "no such table: orders",
                Some(("42P01", "relation \"orders\" does not exist", false)),
            ),
            (
                "an undefined column",
                EngineErrorKind::UndefinedObject,
                "no such column: total",
                Some(("42703", "column \"total\" does not exist", false)),
            ),
            (
                "a sentence of no shape this reads",
                EngineErrorKind::Syntax,
                "the engine stopped",
                None,
            ),
        ] {
            let error = EngineError::new(kind, message);
            let refusal = dialect.refusal(&error);
            match (expected, refusal) {
                (None, reported) => assert!(
                    reported.is_none(),
                    "case {case:?}: expected the wire's own mapping, got {reported:?}"
                ),
                (Some((state, sentence, detailed)), Some(reported)) => {
                    assert_eq!(
                        (reported.sqlstate, reported.message.as_str()),
                        (state, sentence),
                        "case {case:?}: expected {state} {sentence:?}, got {reported:?}"
                    );
                    assert_eq!(
                        reported.detail.is_some(),
                        detailed,
                        "case {case:?}: expected a detail block: {detailed}, got {reported:?}"
                    );
                    if detailed {
                        let detail = reported.detail.unwrap_or_default();
                        assert!(
                            detail.contains(&format!("code:      {NULL_INTO_NOT_NULL_CODE}")),
                            "case {case:?}: the detail block must carry the warehouse's error \
                             number, got {detail:?}"
                        );
                    }
                }
                (Some(expected), None) => panic!(
                    "case {case:?}: expected {expected:?}, got the wire's own mapping"
                ),
            }
        }
    }

    /// A login with a credential the control plane minted is refused as an IAM
    /// authentication failure; a login of the cluster's own admin user is left
    /// to the wire's own words, and so is a refusal that is not an
    /// authentication failure.
    #[test]
    fn an_iam_login_is_refused_as_an_iam_authentication() {
        let dialect = ClusterSql::new();
        let failed = LoginRefusal::AuthenticationFailed {
            user: "whoever".to_string(),
            password_given: true,
        };
        for (case, user, expected) in [
            (
                "an auto-created credential",
                "IAMA:scopeduser",
                Some("IAM authentication failed for user \"IAMA:scopeduser\"".to_string()),
            ),
            (
                "a credential for an existing user",
                "IAM:analyst",
                Some("IAM authentication failed for user \"IAM:analyst\"".to_string()),
            ),
            (
                "a role identity",
                "IAMR:WarehouseAdmin",
                Some("IAM authentication failed for user \"IAMR:WarehouseAdmin\"".to_string()),
            ),
            ("the cluster's admin user", "adminuser", None),
        ] {
            let reported = dialect.login_refusal(&failed, user);
            assert_eq!(
                reported.as_ref().map(|(_, message)| message.clone()),
                expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
        assert!(
            dialect
                .login_refusal(
                    &LoginRefusal::UnknownDatabase {
                        database: "nowhere".to_string()
                    },
                    "IAM:analyst"
                )
                .is_none(),
            "case a database that is not there: expected the wire's own words"
        );
    }

    /// A credential minted with `AutoCreate` logs on under the `IAMA:` prefix
    /// and runs as the identity's own database user; every other login runs as
    /// the name it logged on under.
    #[test]
    fn an_auto_created_credential_runs_as_the_identitys_database_user() {
        let dialect = ClusterSql::new();
        for (case, login, expected) in [
            ("an auto-created credential", "IAMA:analyst", "IAM:analyst"),
            ("a credential for an existing user", "IAM:analyst", "IAM:analyst"),
            ("a role identity", "IAMR:WarehouseAdmin", "IAMR:WarehouseAdmin"),
            ("the cluster's admin user", "adminuser", "adminuser"),
            ("a name that merely starts the same", "IAMAnalyst", "IAMAnalyst"),
        ] {
            let ran_as = dialect.session_user(login);
            assert_eq!(
                ran_as, expected,
                "case {case:?}: expected {login:?} to run as {expected:?}, got {ran_as:?}"
            );
        }
    }
}
