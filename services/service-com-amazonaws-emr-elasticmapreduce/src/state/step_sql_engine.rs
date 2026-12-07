// SPDX-License-Identifier: CC0-1.0

//! RUNNING the statements a step's SQL client submits, against the cluster's Hive metastore
//! and the data that metastore's tables point at.
//!
//! "command-runner.jar … lets you run commands on your cluster" (Amazon EMR documentation),
//! and one of the commands an Amazon EMR cluster provides is its SQL client
//! ([`super::step_sql_cli`], the program this module answers for). What such a client DOES is
//! run statements, so this is where they are run:
//!
//! * a statement whose whole effect is a change to the metastore is APPLIED to it — the AWS
//!   Glue Data Catalog, for a cluster whose configuration selects it
//!   ([`super::uses_glue_data_catalog`]) — through the one place this crate applies one
//!   ([`super::step_metastore_ddl`]);
//! * a statement whose only effect is READING is COMPUTED: every relation it names is
//!   resolved in that catalog, the objects the relation's location (and the location of each
//!   of its partitions) holds are read out of this emulator's own Amazon S3, decoded as the
//!   table's own SerDe says they are laid out, loaded into this workspace's in-process SQL
//!   engine and the statement is run over them. What the client prints is what that engine
//!   answered — never a value synthesised from the statement.
//! * a statement whose effect is ROWS written to a table's own data is PERFORMED against that
//!   data: the rows it adds are the ones the engine computed for it, written as an object
//!   under the location the catalog records for the table and laid out the way the objects
//!   already there are ([`perform_insert`]), so the next read of that table — through this
//!   module or through the catalog's own API — answers them.
//!
//! The two readings a query over a Data Catalog table needs — what the objects at a location
//! hold, and how a relation is handed to the engine — are the workspace's ONE reading of
//! each ([`::service_common::catalog_table_rows`]); nothing about either is decided here, and
//! the object an insert WRITES is laid out by that same module's inverse of the first, so one
//! table cannot be written one way and read another.
//!
//! A statement submitted by a Spark SESSION may also name a relation the session itself holds —
//! a dataset the program registered as a temporary view ([`SessionView`]) — which is resolved in
//! that session rather than in the metastore, ahead of a table of the same name, and loaded into
//! the same engine the statement is planned and run in. Its rows come from the session, so a
//! statement over one costs the catalog nothing and asks nothing of the role's permissions.
//!
//! Everything else is a statement nothing here performs, and the client answers for nothing
//! of it ([`SqlFault::NotPerformed`]), so its step reports that its work was not run rather
//! than a success for an effect nobody applied.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

use ::service_com_amazonaws_glue_awsglue::state as glue_state;
use ::service_common::catalog_table_rows as catalog_rows;
use ::service_common::sql_wire_planes::sql_engine::{Cell, DatabaseEngine, EngineView, ResultSet};
use sqlparser::ast::{
    visit_relations, visit_relations_mut, Insert, ObjectName, ObjectNamePart, Statement,
    TableObject,
};

use super::*;

/// How many relations ONE statement may read. CHOSEN: a bound on the catalog lookups and the
/// object reads one statement can cost.
const MAX_RELATIONS_PER_STATEMENT: usize = 8;

/// How many partitions of one relation are read. CHOSEN: a bound on how many locations one
/// relation's data is gathered from.
const MAX_PARTITIONS_READ: usize = 64;

/// How many objects are read from ONE location. CHOSEN: a bound on the objects one relation's
/// data is gathered from, beside the bytes each object carries (which is the transfer's own
/// bound, [`MAX_TRANSFERRED_BYTES`]).
const MAX_OBJECTS_PER_LOCATION: usize = 32;

/// How many rows of one relation one statement reads. CHOSEN: a bound on what this process
/// holds for one statement.
const MAX_ROWS_PER_RELATION: usize = 20_000;

/// The database a GLOBAL temporary view of a session is addressed in, which is the database
/// such a view "is tied to" (`DataFrame.createGlobalTempView`) — a view of the session itself
/// is addressed by its name alone.
const GLOBAL_TEMP_DATABASE: &str = "global_temp";

/// How many rows of an ANSWER one client invocation prints, beside the engine's own ceiling on
/// the rows and the bytes one answer may hold at all
/// (`sql_engine::MAX_RESULT_ROWS`/`MAX_RESULT_BYTES`). CHOSEN: what a step's command writes
/// reaches its own log files ([`super::step_logs`], which keep a bounded amount of it), so what
/// is RENDERED here is bounded too.
const MAX_ROWS_ANSWERED: usize = 10_000;

/// How many bytes of printed answer one client invocation writes, for the same reason. CHOSEN,
/// in the units the step's log files are bounded in.
const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// How a row of an answer is written: Hive's own column separator for the records a client
/// prints.
const COLUMN_SEPARATOR: char = '\t';

/// What a printed cell carrying no value holds, as a Hive client writes one.
const NULL_CELL: &str = "NULL";

/// What one statement of a step's SQL client ANSWERED.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StatementAnswer {
    /// A change the metastore applied. Such a statement answers no rows.
    Applied,
    /// The rows a query answered, each already rendered as the client prints it.
    Rows(Vec<String>),
}

/// The same, as the ENGINE answered it: the rows with their columns and their values, before
/// any one caller renders them.
///
/// A SQL client prints them ([`printed_rows`]); a Spark session hands them to the program that
/// submitted the statement as the columns and values they are
/// ([`super::spark_session_sql`]), which is why the engine's own answer is what this carries.
pub(super) enum StatementResult {
    /// A change the metastore applied.
    Applied,
    /// What the engine answered: its columns, and its rows in the order it answered them.
    Answered(ResultSet),
}

/// Why a statement answered nothing.
#[derive(Debug, Clone)]
pub(super) enum SqlFault {
    /// The statement RAN and was refused: the driver's own error, which is what the step
    /// reports when the command line's client exits on it.
    Driver(StepFailure),
    /// Nothing performed the statement at all — there is no store to read the relation's data
    /// out of, or the data is past a bound of this emulator — so there is no answer about it.
    /// The client answers for nothing of the invocation, and its step reports that its work
    /// was not run.
    NotPerformed,
}

impl SqlFault {
    /// The driver error `message` is, for a refusal the statement's own run answered.
    fn driver(reason: &str, message: String) -> Self {
        Self::Driver(StepFailure {
            reason: reason.to_string(),
            message,
        })
    }
}

/// One relation of the SESSION a statement was submitted from: a dataset the program
/// registered as a temporary view ([`super::spark_session_sql`]).
///
/// Such a view is held by the session, not by the metastore, so the session is what supplies
/// its columns and its rows — and a statement that names one is run over exactly those rows,
/// in the same engine and by the same plan as a relation read off the catalog.
#[derive(Debug, Clone)]
pub(super) struct SessionView {
    /// The name the session registered the view under.
    pub(super) name: String,
    /// Whether it is a GLOBAL temporary view, which a statement addresses in
    /// [`GLOBAL_TEMP_DATABASE`] rather than by its name alone.
    pub(super) global: bool,
    /// Its columns in order, each with the type the dataset holds it as.
    pub(super) columns: Vec<(String, String)>,
    /// Its rows, each value as the text the relation holds it as — the reading every other
    /// relation this engine loads is held under.
    pub(super) rows: Vec<Vec<Option<String>>>,
}

/// Every relation reference of `statement` that is resolved in the METASTORE: the tables it
/// names, less the names the session's own temporary views answer for.
///
/// A temporary view shadows a metastore table of the same name, because a session resolves its
/// own relations before it reaches the metastore at all — so nothing about such a name is asked
/// of the catalog, neither its definition nor whether the role may read it.
pub(super) fn catalog_references(
    statement: &Statement,
    database: &str,
    views: &[SessionView],
) -> Vec<TableReference> {
    let mut references = statement_tables(statement, database);
    if views.is_empty() {
        return references;
    }
    let held = view_references(statement, database, views);
    references.retain(|reference| !held.contains(reference));
    references
}

/// The references the session's own views answer for, as [`statement_tables`] renders them.
fn view_references(
    statement: &Statement,
    database: &str,
    views: &[SessionView],
) -> Vec<TableReference> {
    let defined = cte_names(statement);
    let mut held: Vec<TableReference> = Vec::new();
    let _: ::std::ops::ControlFlow<()> = visit_relations(statement, |name| {
        if session_view_named(name, &defined, views).is_some() {
            if let Some(reference) = table_reference(name, database, &defined) {
                if !held.contains(&reference) {
                    held.push(reference);
                }
            }
        }
        ::std::ops::ControlFlow::Continue(())
    });
    held
}

/// Which of the session's views a relation name is answered by, as its place in `views`.
///
/// A LOCAL temporary view answers a name spelled by ITSELF and a GLOBAL one a name spelled in
/// the database such views are tied to, which is the scope a session resolves either in: a name
/// the statement qualifies with any other database is the metastore's. The name is matched
/// without regard to case, as every other relation name of a session is, and a name the
/// statement DEFINES itself (a common table expression) names no view.
fn session_view_named(
    name: &ObjectName,
    defined: &[String],
    views: &[SessionView],
) -> Option<usize> {
    let rendered = name.to_string();
    let parts: Vec<&str> = rendered.split('.').map(unquote).collect();
    let (named, global) = match parts.as_slice() {
        [table] => {
            if defined.contains(&glue_state::fold_name(table)) {
                return None;
            }
            (*table, false)
        }
        [qualifier, table] if glue_state::fold_name(qualifier) == GLOBAL_TEMP_DATABASE => {
            (*table, true)
        }
        _ => return None,
    };
    if named.is_empty() {
        return None;
    }
    views.iter().position(|view| {
        view.global == global && glue_state::fold_name(&view.name) == glue_state::fold_name(named)
    })
}

/// The session's views as ONE statement sees them: the views the session holds, and the engine
/// table each view the statement NAMES was loaded in.
struct SessionRelations<'a> {
    /// Every view the session registered, in the order it supplied them.
    registered: &'a [SessionView],
    /// The engine table each named view is held in, by that view's place in `registered`.
    held: HashMap<usize, String>,
}

impl<'a> SessionRelations<'a> {
    /// Hold every view `statement` names in the engine, so the statement can be rewritten to
    /// name the tables they were loaded in.
    ///
    /// Only the views the statement NAMES are loaded: a session may hold many, and what a
    /// statement is planned over is the relations it carries. A view holding more rows than one
    /// relation of a statement is read with is one this statement could only be run over part
    /// of, and part of a relation is no answer about it.
    fn loaded(
        statement: &Statement,
        views: &'a [SessionView],
        engine: &DatabaseEngine,
        view: &mut EngineView,
    ) -> Result<Self, SqlFault> {
        let mut held = HashMap::new();
        if views.is_empty() {
            return Ok(Self {
                registered: views,
                held,
            });
        }
        let defined = cte_names(statement);
        let mut named: Vec<usize> = Vec::new();
        let _: ::std::ops::ControlFlow<()> = visit_relations(statement, |name| {
            if let Some(index) = session_view_named(name, &defined, views) {
                if !named.contains(&index) {
                    named.push(index);
                }
            }
            ::std::ops::ControlFlow::Continue(())
        });
        if named.len() > MAX_RELATIONS_PER_STATEMENT {
            return Err(SqlFault::NotPerformed);
        }
        for (position, index) in named.into_iter().enumerate() {
            let Some(registered) = views.get(index) else {
                continue;
            };
            if registered.rows.len() > MAX_ROWS_PER_RELATION {
                return Err(SqlFault::NotPerformed);
            }
            let engine_name = format!("session_view_{position}");
            catalog_rows::load_relation(
                engine,
                view,
                &engine_name,
                &registered.columns,
                &registered.rows,
            )
            .map_err(|error| {
                SqlFault::driver(
                    QUERY_FAILED_REASON,
                    format!(
                        "Failed to read temporary view {}: {}",
                        registered.name, error.message
                    ),
                )
            })?;
            held.insert(index, engine_name);
        }
        Ok(Self {
            registered: views,
            held,
        })
    }

    /// The engine table a relation name is held in by one of these views, or `None` for a name
    /// no view of the session answers for.
    fn engine_name(&self, name: &ObjectName, defined: &[String]) -> Option<&str> {
        let index = session_view_named(name, defined, self.registered)?;
        self.held.get(&index).map(String::as_str)
    }
}

/// Run ONE statement and answer what it came to.
///
/// `database` is the session's current database, which an unqualified name resolves in;
/// `objects` is the store the relations' data is read from, and a statement that needs it
/// where there is none is performed by nothing. `access` is what the role the step runs as may
/// do in the metastore ([`super::step_catalog_access`]): reaching the catalog is a call of
/// that role, so a table whose resolution its permissions deny — and a change they deny — is
/// refused with the catalog's own error BEFORE anything is read or written, exactly as the
/// metastore client is refused.
pub(super) fn run_statement(
    catalog: &::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    objects: Option<&StepObjectCli>,
    access: Option<&StepCatalogAccess>,
    statement: &Statement,
    database: &str,
    now: SystemTime,
) -> Result<StatementAnswer, SqlFault> {
    // A step's SQL CLIENT submits its statements from a command line rather than from a Spark
    // session, so there is no session holding temporary views for one of them to name.
    match run_statement_for(catalog, objects, access, statement, database, now, &[])? {
        StatementResult::Applied => Ok(StatementAnswer::Applied),
        StatementResult::Answered(answered) => {
            printed_rows(&answered.rows).map(StatementAnswer::Rows)
        }
    }
}

/// Run ONE statement and answer what the ENGINE answered, for a caller that reports a
/// statement's answer as the columns and values it holds rather than as printed lines
/// ([`StatementResult`]). Every decision above is this function's; [`run_statement`] is this
/// one with the answer rendered the way a SQL client prints it.
///
/// `views` are the relations the SESSION that submitted the statement holds — the datasets a
/// program registered as temporary views ([`SessionView`]) — which a name of the statement is
/// resolved against before the metastore is reached.
pub(super) fn run_statement_for(
    catalog: &::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    objects: Option<&StepObjectCli>,
    access: Option<&StepCatalogAccess>,
    statement: &Statement,
    database: &str,
    now: SystemTime,
    views: &[SessionView],
) -> Result<StatementResult, SqlFault> {
    let catalog_id = glue_state::resolve_catalog_id(None);
    if let Some(change) = metastore_change(statement, database) {
        if let Some(refused) = access.and_then(|access| access.change_refusal(&change)) {
            return Err(SqlFault::Driver(refused));
        }
        return match apply_metastore_change(&mut catalog.lock(), &catalog_id, &change, now) {
            Ok(()) => Ok(StatementResult::Applied),
            Err(failure) => Err(SqlFault::Driver(failure)),
        };
    }
    let metastore = Metastore {
        catalog,
        catalog_id: &catalog_id,
        objects,
    };
    if let Some(insert) = relation_insert(statement) {
        return perform_insert(&metastore, access, insert, database, views);
    }
    if !reads_only(statement) {
        return Err(SqlFault::NotPerformed);
    }
    if let Some(access) = access {
        // Every table the read resolves IN THE METASTORE, in the order the client resolves
        // them: the first one the role may not read is where the client stops. A name the
        // session's own views answer for reaches no metastore, so the role's permissions over
        // it are not asked about.
        for reference in catalog_references(statement, database, views) {
            if let Some(refused) = access.table_refusal(&reference) {
                return Err(SqlFault::Driver(refused));
            }
        }
    }
    answer_query(&metastore, statement, database, views).map(StatementResult::Answered)
}

/// One relation of a statement, as the catalog describes it: the table the engine holds it
/// in, its columns, and every location its rows live under.
#[derive(Debug, Clone)]
struct RelationPlan {
    /// The name the engine holds this relation under, which the statement is rewritten to
    /// name.
    engine_name: String,
    /// Every column the relation has, in order: the table's own columns and then its
    /// partition columns, each with the type the catalog records for it.
    columns: Vec<(String, String)>,
    /// Which fields of a record the table's own columns are, which is their position in it.
    picked: Vec<usize>,
    /// How the objects at the relation's locations decode.
    format: catalog_rows::TextFormat,
    /// One entry per location the relation's rows live under: the location, and the partition
    /// values every row read there carries.
    sources: Vec<(String, Vec<Option<String>>)>,
}

/// WHERE a statement's relations are resolved and read: the metastore this emulator holds, the
/// catalog its entries live under, and the store the relations' data is read out of as the role
/// the step runs as.
///
/// The three travel together because they are one question — what a relation IS and where its
/// rows live — asked by each of the paths below.
struct Metastore<'a> {
    /// The AWS Glue Data Catalog of this emulator, which is the cluster's Hive metastore.
    catalog: &'a ::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    /// The catalog its databases and tables live under.
    catalog_id: &'a str,
    /// What the relations' data is read out of, and `None` for a command with no program that
    /// reaches the object store.
    objects: Option<&'a StepObjectCli>,
}

/// Compute what a read-only statement answers over the metastore's own data.
fn answer_query(
    metastore: &Metastore<'_>,
    statement: &Statement,
    database: &str,
    views: &[SessionView],
) -> Result<ResultSet, SqlFault> {
    let engine = DatabaseEngine::open().map_err(|_| SqlFault::NotPerformed)?;
    let mut view = EngineView::default();
    let session = SessionRelations::loaded(statement, views, &engine, &mut view)?;
    let plans = loaded_relations(metastore, statement, database, views, &engine, &mut view)?;
    let rewritten = rewritten_statement(statement, database, &plans, &session);
    // WHAT THE RUN MAY COST is the engine's own, and none of it is reachable from the
    // statement: it interrupts a statement that outlives its deadline
    // (`sql_engine::STATEMENT_DEADLINE`, checked by the engine's progress handler), and refuses
    // one whose answer would hold more rows than `sql_engine::MAX_RESULT_ROWS` or more bytes
    // than `sql_engine::MAX_RESULT_BYTES`, charged as each value is read rather than after it
    // was allocated. A statement past any of them is an error here, not an answer.
    engine
        .execute_as(&mut view, &rewritten)
        .map_err(|error| SqlFault::driver(QUERY_FAILED_REASON, error.message))
}

/// Describe every relation `statement` names off the catalog, read its rows out of this
/// emulator's own Amazon S3 and HOLD each in the engine, answering the plans so the statement
/// can be rewritten to name the tables the engine holds them in.
///
/// The relations are described under the catalog's guard and their DATA is read with it
/// released: the read reaches the object store, which is another service of this emulator.
fn loaded_relations(
    metastore: &Metastore<'_>,
    statement: &Statement,
    database: &str,
    views: &[SessionView],
    engine: &DatabaseEngine,
    view: &mut EngineView,
) -> Result<Vec<(TableReference, RelationPlan)>, SqlFault> {
    // The relations the statement names, each ONCE: the walk that collects them keeps a name
    // it has already seen out ([`statement_tables`]), so a self-join or a name used in two
    // subqueries is one relation here — read, loaded and counted against the bound once. A name
    // the session's own views answer for is none of the metastore's
    // ([`catalog_references`]).
    let references = catalog_references(statement, database, views);
    if references.len() > MAX_RELATIONS_PER_STATEMENT {
        return Err(SqlFault::NotPerformed);
    }
    let plans: Vec<(TableReference, RelationPlan)> = {
        let held = metastore.catalog.lock();
        references
            .iter()
            .enumerate()
            .map(|(index, reference)| {
                planned_relation(&held, metastore.catalog_id, reference, index)
                    .map(|plan| (reference.clone(), plan))
            })
            .collect::<Result<Vec<(TableReference, RelationPlan)>, SqlFault>>()?
    };
    if !plans.is_empty() && metastore.objects.is_none() {
        // There is nothing to read the relations' data out of, so nothing computed this
        // statement.
        return Err(SqlFault::NotPerformed);
    }
    for (reference, plan) in &plans {
        let rows = relation_rows(metastore.objects, plan)?;
        catalog_rows::load_relation(engine, view, &plan.engine_name, &plan.columns, &rows)
            .map_err(|error| {
                SqlFault::driver(
                    QUERY_FAILED_REASON,
                    format!(
                        "Failed to read table {}.{}: {}",
                        reference.database, reference.name, error.message
                    ),
                )
            })?;
    }
    Ok(plans)
}

/// The `INSERT` this module performs, or `None` for every other statement and for a form of
/// one this module performs nothing of.
///
/// What is performed is the form whose whole effect is ROWS written to the data of ONE table
/// of the metastore: the rows its source answers, appended to that table's data or replacing
/// it. Every other form carries an effect this module does not apply — a conflict clause that
/// changes a row the table already holds, a partition spec naming where the rows land, a
/// `RETURNING` the client reads back — so a statement in one of them is performed by nothing
/// rather than part-performed.
fn relation_insert(statement: &Statement) -> Option<&Insert> {
    let Statement::Insert(insert) = statement else {
        return None;
    };
    if !matches!(insert.table, TableObject::TableName(_)) {
        return None;
    }
    (insert.source.is_some()
        && insert.partitioned.is_none()
        && insert.on.is_none()
        && insert.returning.is_none()
        && insert.or.is_none()
        && insert.after_columns.is_empty()
        && insert.table_alias.is_none()
        && !insert.ignore
        && !insert.replace_into)
        .then_some(insert)
}

/// Whether `statement` WRITES the data of a relation in the form this module performs
/// ([`relation_insert`]).
///
/// What a step's SQL client may be asked for is read off the statement before any of it runs
/// ([`super::step_sql_cli`]), and the cluster's step runner reads the same class off a command
/// line that is nothing but that client's invocation ([`read_step_work`]), so both ask here.
pub(super) fn writes_relation_data(statement: &Statement) -> bool {
    relation_insert(statement).is_some()
}

/// WRITE the rows `insert` answers into the data of the table it names.
///
/// "A Data Catalog table says where its data lives" (`StorageDescriptor$Location`), so what an
/// insert into such a table comes to is an object written under that location, laid out as the
/// table's own SerDe says its objects are ([`catalog_rows::object_text`]) — which is why the
/// next read of the table through this same catalog answers the rows that were written. An
/// `INSERT OVERWRITE` replaces the data there rather than adding to it, so the objects the
/// location held are removed.
///
/// The ROWS are the engine's: the table is held in it as an EMPTY copy of itself and the
/// statement is run against that copy, so what is written is exactly the rows the statement
/// added — computed by the engine over the relations its source names, with the engine's own
/// answer to a statement whose values do not fit the table's columns. Nothing is synthesised
/// from the statement's text.
///
/// Reaching the table at all is a metastore call of the role the step runs as, so it is
/// decided against that role's permissions before anything is read or written, exactly as a
/// read is.
fn perform_insert(
    metastore: &Metastore<'_>,
    access: Option<&StepCatalogAccess>,
    insert: &Insert,
    database: &str,
    views: &[SessionView],
) -> Result<StatementResult, SqlFault> {
    let TableObject::TableName(name) = &insert.table else {
        return Err(SqlFault::NotPerformed);
    };
    let target = table_reference(name, database, &[]).ok_or(SqlFault::NotPerformed)?;
    let source = insert.source.as_deref().ok_or(SqlFault::NotPerformed)?;
    let read = Statement::Query(Box::new(source.clone()));
    if let Some(access) = access {
        // The table written to is resolved first, as the client resolves it, and then every
        // relation the source reads: the first one the role may not reach is where the client
        // stops, and nothing is read or written at all.
        for reference in ::std::iter::once(target.clone())
            .chain(catalog_references(&read, database, views))
        {
            if let Some(refused) = access.table_refusal(&reference) {
                return Err(SqlFault::Driver(refused));
            }
        }
    }
    // The write is made through the ONE program of the command's environment that reaches the
    // object store, so a command with none reaches it here either.
    let objects = metastore.objects.ok_or(SqlFault::NotPerformed)?;
    let engine = DatabaseEngine::open().map_err(|_| SqlFault::NotPerformed)?;
    let mut view = EngineView::default();
    let session = SessionRelations::loaded(&read, views, &engine, &mut view)?;
    let plans = loaded_relations(metastore, &read, database, views, &engine, &mut view)?;
    let written = {
        let held = metastore.catalog.lock();
        planned_relation(&held, metastore.catalog_id, &target, plans.len())?
    };
    // A table whose rows live under a PARTITION's own location is one an insert carrying no
    // partition spec places nowhere, so nothing of it is performed.
    if written.picked.len() != written.columns.len() {
        return Err(SqlFault::NotPerformed);
    }
    let [(location, _)] = written.sources.as_slice() else {
        return Err(SqlFault::NotPerformed);
    };
    let Some((bucket, prefix)) = glue_state::split_s3_location(location) else {
        return Err(SqlFault::NotPerformed);
    };
    catalog_rows::load_relation(
        &engine,
        &mut view,
        &written.engine_name,
        &written.columns,
        &[],
    )
    .map_err(|error| SqlFault::driver(QUERY_FAILED_REASON, error.message))?;
    engine
        .execute_as(
            &mut view,
            &engine_insert(&written, insert, &read, database, &plans, &session),
        )
        .map_err(|error| SqlFault::driver(QUERY_FAILED_REASON, error.message))?;
    let held = engine
        .execute_as(
            &mut view,
            &format!(
                "SELECT * FROM {}",
                catalog_rows::quote_identifier(&written.engine_name)
            ),
        )
        .map_err(|error| SqlFault::driver(QUERY_FAILED_REASON, error.message))?;
    if held.rows.len() > MAX_ROWS_ANSWERED {
        return Err(SqlFault::NotPerformed);
    }
    let names: Vec<String> = written
        .columns
        .iter()
        .map(|(column, _)| column.clone())
        .collect();
    let text = catalog_rows::object_text(&names, &written_rows(&held.rows), &written.format)
        .ok_or(SqlFault::NotPerformed)?;
    // WHAT THE LOCATION ALREADY HOLDS, with one object to spare: a location past that bound is
    // one this statement could neither name a free object under nor replace the data of.
    let kept = objects
        .listed_objects(&bucket, &prefix, MAX_OBJECTS_PER_LOCATION + 1)
        .map_err(|_unread| SqlFault::NotPerformed)?;
    if kept.len() > MAX_OBJECTS_PER_LOCATION {
        return Err(SqlFault::NotPerformed);
    }
    if insert.overwrite {
        for object in kept
            .iter()
            .filter(|object| !catalog_rows::is_hidden_key(&object.key))
        {
            objects
                .delete_object(&S3Object {
                    bucket: bucket.clone(),
                    key: object.key.clone(),
                })
                .map_err(|answered| SqlFault::driver(QUERY_FAILED_REASON, answered))?;
        }
    }
    let key = written_key(&prefix, &kept).ok_or(SqlFault::NotPerformed)?;
    objects
        .put_object(
            &S3Object {
                bucket: bucket.clone(),
                key,
            },
            &text,
        )
        .map_err(|answered| SqlFault::driver(QUERY_FAILED_REASON, answered))?;
    Ok(StatementResult::Applied)
}

/// The statement the ENGINE is handed for `insert`: the rows its source answers, written into
/// the empty copy of the table the engine holds.
///
/// The source is rendered with every relation it names rewritten to the table the engine holds
/// that relation in ([`rewritten_statement`]), and the columns the statement names are carried
/// over as it named them, so which value lands in which column is the engine's reading of the
/// statement rather than a mapping made here.
fn engine_insert(
    written: &RelationPlan,
    insert: &Insert,
    read: &Statement,
    database: &str,
    plans: &[(TableReference, RelationPlan)],
    session: &SessionRelations<'_>,
) -> String {
    let named: Vec<String> = insert
        .columns
        .iter()
        .map(|column| catalog_rows::quote_identifier(&column.value))
        .collect();
    let columns = if named.is_empty() {
        String::new()
    } else {
        format!(" ({})", named.join(", "))
    };
    format!(
        "INSERT INTO {}{} {}",
        catalog_rows::quote_identifier(&written.engine_name),
        columns,
        rewritten_statement(read, database, plans, session)
    )
}

/// The rows the engine holds, as the fields of the object they are written into: a cell
/// carrying no value is a field with none, and every other cell is the text the client would
/// print for it.
fn written_rows(rows: &[Vec<Cell>]) -> Vec<Vec<Option<String>>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Cell::Null => None,
                    held => Some(printed_cell(held)),
                })
                .collect()
        })
        .collect()
}

/// The key the object an insert writes lands at, and `None` when the location already holds an
/// object under every name this writer would use.
///
/// The name is the one Hive's own writer gives a file of a table's data — the task's number
/// and its attempt — and the number is the lowest the location does not already hold, so each
/// insert into a table adds one object beside the ones its data is already in rather than
/// writing over one.
fn written_key(prefix: &str, held: &[ListedObject]) -> Option<String> {
    let directory = if prefix.is_empty() || prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    (0..=MAX_OBJECTS_PER_LOCATION)
        .map(|index| format!("{directory}{index:06}_0"))
        .find(|candidate| !held.iter().any(|object| object.key == *candidate))
}

/// The rows an answer PRINTS, bounded by what one client invocation writes.
///
/// The engine already refused an answer past its own row and byte ceilings, and this is what
/// the CLIENT may print of the answer it did give: a larger one is an answer this emulator did
/// not write whole, so nothing is reported for the statement rather than part of its rows
/// ([`SqlFault::NotPerformed`]). The text is built row by row and charged as it is built, so a
/// bound is reached before the rest is rendered.
fn printed_rows(rows: &[Vec<Cell>]) -> Result<Vec<String>, SqlFault> {
    if rows.len() > MAX_ROWS_ANSWERED {
        return Err(SqlFault::NotPerformed);
    }
    let mut printed: Vec<String> = Vec::with_capacity(rows.len());
    let mut bytes = 0usize;
    for row in rows {
        let line = printed_row(row.as_slice());
        bytes = bytes.saturating_add(line.len());
        if bytes > MAX_ANSWER_BYTES {
            return Err(SqlFault::NotPerformed);
        }
        printed.push(line);
    }
    Ok(printed)
}

/// `FailureDetails$Reason` for a statement the engine that ran it refused, beside the
/// engine's own message for it.
pub const QUERY_FAILED_REASON: &str = "The statement the step submitted failed.";

/// Describe one relation off the stored table the catalog holds for it.
fn planned_relation(
    catalog: &glue_state::ComAmazonawsGlueAwsglueState,
    catalog_id: &str,
    reference: &TableReference,
    index: usize,
) -> Result<RelationPlan, SqlFault> {
    let not_found =
        || SqlFault::driver(TABLE_NOT_FOUND_REASON, table_not_found_message(reference));
    let table = catalog
        .database_in_any_region(catalog_id, &reference.database)
        .ok_or_else(not_found)?
        .tables
        .get(&glue_state::fold_name(&reference.name))
        .ok_or_else(not_found)?;
    let storage = table.storage_descriptor.as_ref();
    let data_columns: Vec<(String, String)> = storage
        .and_then(|descriptor| descriptor.columns.as_ref())
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    (
                        column.name.clone(),
                        column.r#type.clone().unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let partition_columns: Vec<(String, String)> = table
        .partition_keys
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|column| {
            (
                column.name.clone(),
                column.r#type.clone().unwrap_or_default(),
            )
        })
        .collect();
    let serde_parameters: HashMap<String, String> = storage
        .and_then(|descriptor| descriptor.serde_info.as_ref())
        .and_then(|serde| serde.parameters.clone())
        .unwrap_or_default();
    let format = catalog_rows::text_format(
        &serde_parameters,
        &table.parameters.clone().unwrap_or_default(),
    );
    let table_location = storage
        .and_then(|descriptor| descriptor.location.clone())
        .unwrap_or_default();
    // WHERE the rows live: a partitioned table keeps them under each partition's own
    // location, and every row read there carries that partition's values; an unpartitioned
    // one keeps them under the table's location.
    let sources: Vec<(String, Vec<Option<String>>)> = if partition_columns.is_empty() {
        vec![(table_location, Vec::new())]
    } else {
        // A table with more partitions than one statement reads is a table this query could
        // only read PART of, and part of a table is no answer about it.
        if table.partitions.len() > MAX_PARTITIONS_READ {
            return Err(SqlFault::NotPerformed);
        }
        table
            .partitions
            .values()
            .map(|partition| {
                let location = partition
                    .storage_descriptor
                    .as_ref()
                    .and_then(|descriptor| descriptor.location.clone())
                    .unwrap_or_default();
                (
                    location,
                    partition
                        .values
                        .iter()
                        .map(|value| Some(value.clone()))
                        .collect(),
                )
            })
            .collect()
    };
    let picked: Vec<usize> = (0..data_columns.len()).collect();
    let mut columns = data_columns;
    columns.extend(partition_columns);
    Ok(RelationPlan {
        engine_name: format!("relation_{index}"),
        columns,
        picked,
        format,
        sources,
    })
}

/// Read every row of one relation out of this emulator's own Amazon S3.
fn relation_rows(
    objects: Option<&StepObjectCli>,
    plan: &RelationPlan,
) -> Result<Vec<Vec<Option<String>>>, SqlFault> {
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    for (location, partition_values) in &plan.sources {
        let Some((bucket, prefix)) = glue_state::split_s3_location(location) else {
            // A location this emulator cannot read data out of — one naming no bucket of its
            // own object store (another filesystem's, say), and one the catalog holds none at
            // all — is data nothing here read: the statement is answered by nothing rather
            // than over the rows it could reach, which would be part of the relation reported
            // as the whole of it.
            return Err(SqlFault::NotPerformed);
        };
        let Some(objects) = objects else {
            return Err(SqlFault::NotPerformed);
        };
        let texts = objects
            .text_objects_under(&bucket, &prefix, MAX_OBJECTS_PER_LOCATION + 1)
            .map_err(|_unread| SqlFault::NotPerformed)?;
        // A location holding more objects than one statement reads is one this query could
        // only read PART of: the bound is asked for with one object to spare, so a location
        // past it is known to be past it rather than read short.
        if texts.len() > MAX_OBJECTS_PER_LOCATION {
            return Err(SqlFault::NotPerformed);
        }
        for (key, text) in texts {
            // The markers a writer leaves beside the data are none of a table's splits.
            if catalog_rows::is_hidden_key(&key) {
                continue;
            }
            let room = MAX_ROWS_PER_RELATION.saturating_sub(rows.len());
            let read = catalog_rows::object_rows(text.as_bytes(), &plan.format, &plan.picked, room)
                .map_err(|_refused| SqlFault::NotPerformed)?;
            for mut row in read {
                row.extend(partition_values.iter().cloned());
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

/// `statement` with every relation it names rewritten to the table the engine holds that
/// relation in, rendered as the SQL the engine is handed.
///
/// A name the SESSION's own views answer for is rewritten to the table that view was loaded in,
/// and before any metastore name is considered: a temporary view shadows a metastore table of
/// the same name, which is the order a session resolves a relation in.
fn rewritten_statement(
    statement: &Statement,
    database: &str,
    plans: &[(TableReference, RelationPlan)],
    session: &SessionRelations<'_>,
) -> String {
    let mut rewritten = statement.clone();
    let defined = cte_names(statement);
    let _: ::std::ops::ControlFlow<()> = visit_relations_mut(&mut rewritten, |name| {
        if let Some(engine_name) = session.engine_name(name, &defined) {
            *name = ObjectName(vec![ObjectNamePart::Identifier(
                sqlparser::ast::Ident::with_quote('"', engine_name.to_string()),
            )]);
            return ::std::ops::ControlFlow::Continue(());
        }
        if let Some(reference) = table_reference(name, database, &defined) {
            if let Some((_, plan)) = plans.iter().find(|(planned, _)| *planned == reference) {
                *name = ObjectName(vec![ObjectNamePart::Identifier(
                    sqlparser::ast::Ident::with_quote('"', plan.engine_name.clone()),
                )]);
            }
        }
        ::std::ops::ControlFlow::Continue(())
    });
    rewritten.to_string()
}

/// One row as a SQL client prints it: the cells separated by [`COLUMN_SEPARATOR`], with a
/// cell carrying no value written as [`NULL_CELL`].
fn printed_row(row: &[Cell]) -> String {
    row.iter()
        .map(printed_cell)
        .collect::<Vec<String>>()
        .join(&COLUMN_SEPARATOR.to_string())
}

/// One cell as that client prints it.
fn printed_cell(cell: &Cell) -> String {
    match cell {
        Cell::Null => NULL_CELL.to_string(),
        Cell::Integer(value) => value.to_string(),
        Cell::Real(value) => value.to_string(),
        Cell::Text(value) => value.clone(),
        // A value held as bytes is printed as the text those bytes are, which is what a
        // client reading a binary column writes; bytes that are no text print as nothing.
        Cell::Blob(value) => String::from_utf8(value.clone()).unwrap_or_default(),
    }
}
