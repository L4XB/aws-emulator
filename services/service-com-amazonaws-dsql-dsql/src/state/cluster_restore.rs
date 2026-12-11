// SPDX-License-Identifier: CC0-1.0

//! The DATA a cluster created from a point-in-time source carries over: a COPY of
//! the source cluster's own database.
//!
//! A create that names a `source` makes the new cluster "from a source cluster's
//! data at a point in time" (`smithy_query(query="shape",
//! shape="ClusterSource")`), so what the new cluster publishes has to BE that
//! data: its endpoint is a PostgreSQL address a client dials
//! ([`crate::state::cluster_data_plane`]), and a cluster reported as created from a
//! source whose tables are not there would answer every session with an empty
//! database.
//!
//! The copy is the ENGINE's own ([`DatabaseEngine::copy`], the online-backup API,
//! "page for page, so what the copy holds is this database and not a
//! re-derivation of it"), and the created cluster's plane is opened OVER it
//! ([`::service_common::sql_wire_planes::open_sql_wire_plane_over`]) rather than
//! over an engine of its own. Nothing about the source changes: "creating a cluster
//! from a source doesn't change the source cluster"
//! (`smithy_query(query="shape", shape="PointInTimeSource")`), and the backup only
//! reads it.
//!
//! What a copy can be taken of is what the emulator HOLDS: a cluster's database
//! lives in memory for as long as the cluster does, and a deleted cluster's
//! outlives the listener for as long as its recovery window is open
//! ([`crate::state::Cluster::database`]), which is exactly the span a create may
//! name that cluster as a source in.

use ::std::sync::Arc;

use ::service_common::sql_wire_planes::sql_engine::DatabaseEngine;

/// One cluster's own SQL database, as the store and the plane both hold it: the
/// engine behind that cluster's PostgreSQL endpoint, shared rather than copied, so
/// the record and the listener are two holders of ONE database.
pub type ClusterDatabase = Arc<DatabaseEngine>;

/// A COPY of the source cluster's database, for the cluster created from it to be
/// served on.
///
/// `Err` carries what the engine answered, for a caller that reports the restore as
/// failed rather than publishing an endpoint over a database the copy did not make.
///
/// BLOCKING: the engine's backup runs on the calling thread, exactly as a statement
/// does, so an async caller runs it on a blocking pool.
pub fn copied_cluster_database(source: &DatabaseEngine) -> Result<ClusterDatabase, String> {
    source
        .copy()
        .map(Arc::new)
        .map_err(|error| error.message)
}

#[cfg(test)]
mod tests {
    //! The copy, over an engine of the very kind a cluster's data plane serves.
    //! What a create from a source answers is pinned over the service in
    //! `tests/all/cluster_point_in_time_recovery.rs`.

    use ::service_common::sql_wire_planes::sql_engine::{Cell, EngineView};

    use super::*;

    /// A statement run on a database, panicking with what the engine answered.
    fn run(database: &DatabaseEngine, statement: &str) {
        let mut view = EngineView::default();
        database
            .execute_as(&mut view, statement)
            .unwrap_or_else(|error| panic!("case {statement}: the engine refused it: {}", error.message));
    }

    /// The rows one statement answered on a database.
    fn rows(database: &DatabaseEngine, statement: &str) -> Vec<Vec<Cell>> {
        let mut view = EngineView::default();
        database
            .execute_as(&mut view, statement)
            .unwrap_or_else(|error| panic!("case {statement}: the engine refused it: {}", error.message))
            .rows
    }

    /// The copy holds the schema and the rows the source holds, whatever storage
    /// class they are in, and writing to either afterwards leaves the other alone:
    /// they are two databases and not two handles on one.
    #[test]
    fn the_copy_holds_the_source_and_is_a_database_of_its_own() {
        let source = DatabaseEngine::open().expect("the engine starts");
        run(
            &source,
            "CREATE TABLE \"a quoted \"\"name\"\"\" (id INTEGER PRIMARY KEY, label TEXT, \
             weight REAL, payload BLOB, absent TEXT)",
        );
        run(&source, "CREATE VIEW labels AS SELECT label FROM \"a quoted \"\"name\"\"\"");
        run(&source, "CREATE INDEX labelled ON \"a quoted \"\"name\"\"\" (label)");
        for (id, label) in [("1", "'it''s quoted'"), ("2", "'plain'"), ("3", "''")] {
            run(
                &source,
                &format!(
                    "INSERT INTO \"a quoted \"\"name\"\"\" (id, label, weight, payload, absent) \
                     VALUES ({id}, {label}, 1.5, X'00ff10', NULL)"
                ),
            );
        }

        let copy = copied_cluster_database(&source).expect("the engine copies this database");
        for statement in [
            "SELECT id, label, weight, payload, absent FROM \"a quoted \"\"name\"\"\" ORDER BY id",
            "SELECT label FROM labels ORDER BY label",
            "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'labelled'",
        ] {
            let (held, copied) = (rows(&source, statement), rows(&copy, statement));
            assert_eq!(
                copied, held,
                "case {statement}: expected the source's rows {held:?}, got {copied:?}"
            );
        }

        // A write to either database afterwards is that database's own.
        run(&copy, "INSERT INTO \"a quoted \"\"name\"\"\" (id) VALUES (4)");
        assert_eq!(
            rows(&source, "SELECT count(*) FROM \"a quoted \"\"name\"\"\""),
            vec![vec![Cell::Integer(3)]],
            "case a write to the copy: the source must be left as it was"
        );
        assert_eq!(
            rows(&copy, "SELECT count(*) FROM \"a quoted \"\"name\"\"\""),
            vec![vec![Cell::Integer(4)]],
            "case a write to the copy: the copy must hold it"
        );
    }

    /// A source holding nothing copies to a database that is still usable.
    #[test]
    fn an_empty_source_copies_to_a_usable_database() {
        let source = DatabaseEngine::open().expect("the engine starts");
        let copy = copied_cluster_database(&source).expect("an empty database copies");
        run(&copy, "CREATE TABLE after (value TEXT)");
        run(&copy, "INSERT INTO after (value) VALUES ('written')");
        assert_eq!(
            rows(&copy, "SELECT value FROM after"),
            vec![vec![Cell::Text("written".to_string())]],
            "case an empty source: the copy must be a usable database"
        );
    }
}
