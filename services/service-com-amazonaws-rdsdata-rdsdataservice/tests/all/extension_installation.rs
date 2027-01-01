// SPDX-License-Identifier: CC0-1.0

//! Installing an EXTENSION into a database of an Aurora PostgreSQL cluster through the Data
//! API, driven end to end against the services that own the cluster and its secret (the `Cloud`
//! harness of `tests/all/call_preconditions.rs`).
//!
//! RULE under test: `CREATE EXTENSION [IF NOT EXISTS] <name>` installs an extension the
//! cluster's engine SHIPS into the database the call addresses, at the version that extension's
//! own control file declares, and records it in the database's extension catalog — which a
//! later statement reads back. A name the engine ships no control file for is not available, an
//! extension already installed is refused (or skipped, under `IF NOT EXISTS`), an extension
//! whose requirements are not installed needs `CASCADE`, and `DROP EXTENSION` takes it out
//! again.
//!
//! The rows span what the rule generalises over: which extension is installed (one with no
//! requirements, one that requires another, the audit extension whose parameters a session
//! reads), whether it is already installed, whether the statement says `IF NOT EXISTS` or
//! `CASCADE`, and a name the engine does not ship at all.

use serde_json::{json, Value};

use crate::call_preconditions::{message, Cloud, DATABASE};

/// The engine the cluster of these cases runs: extensions are the PostgreSQL family's.
const POSTGRESQL: &str = "aurora-postgresql";

/// RULE: an extension the cluster's engine ships is installed into the database and read back
/// from its catalog, at the version its control file declares.
#[tokio::test]
async fn an_extension_the_engine_ships_is_installed_and_read_back() {
    let cloud = Cloud::new();
    let (cluster, secret) = cloud
        .create_cluster_running("extension-installs", POSTGRESQL, true)
        .await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members["database"] = json!(DATABASE);
        members
    };

    // (case, the extension installed, the version its control file declares)
    //
    // The names and versions are the ones this emulator publishes for every PostgreSQL surface
    // of such a resource (`service_common::pg_extensions::EXTENSIONS`, which carries the
    // published list it is drawn from); `pgcrypto` is not one the issue behind this suite
    // cited.
    let rows: &[(&str, &str, &str)] = &[
        ("the audit extension", "pgaudit", "16.0"),
        ("an extension with no requirements", "pgcrypto", "1.3"),
    ];
    for (case, extension, version) in rows {
        let (status, created) = cloud
            .execute(call(json!({"sql": format!("CREATE EXTENSION {extension}")})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CREATE EXTENSION must be served, got {created}"
        );

        let read = cloud
            .run(call(json!({
                "sql": format!(
                    "SELECT extversion FROM pg_extension WHERE extname = '{extension}'"
                ),
            })))
            .await;
        assert_eq!(
            read["records"][0][0]["stringValue"].as_str(),
            Some(*version),
            "case {case:?}: expected the catalog to hold {extension} at {version}, got {read}"
        );

        // Installing it again is refused, and the conditional form is the idempotent one.
        let (status, again) = cloud
            .execute(call(json!({"sql": format!("CREATE EXTENSION {extension}")})))
            .await;
        assert_eq!(
            (status, message(&again)),
            (
                400,
                format!("ERROR: extension \"{extension}\" already exists; SQLState: 42710")
                    .as_str()
            ),
            "case {case:?}: expected PostgreSQL's own refusal, got {again}"
        );
        let (status, skipped) = cloud
            .execute(call(json!({
                "sql": format!("CREATE EXTENSION IF NOT EXISTS {extension}"),
            })))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the conditional form must be served, got {skipped}"
        );

        // And the drop takes it out of the catalog again.
        let (status, dropped) = cloud
            .execute(call(json!({"sql": format!("DROP EXTENSION {extension}")})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DROP EXTENSION must be served, got {dropped}"
        );
        let read = cloud
            .run(call(json!({
                "sql": format!(
                    "SELECT count(*) AS held FROM pg_extension WHERE extname = '{extension}'"
                ),
            })))
            .await;
        assert_eq!(
            read["records"][0][0]["longValue"].as_i64(),
            Some(0),
            "case {case:?}: expected the catalog to hold it no more, got {read}"
        );
    }
}

/// RULE's other halves: a name the engine ships no control file for is not available, an
/// extension whose requirements are not installed needs `CASCADE`, and a drop of an extension
/// the database does not have is refused.
#[tokio::test]
async fn an_extension_the_engine_does_not_ship_or_whose_requirements_are_missing_is_refused() {
    let cloud = Cloud::new();
    let (cluster, secret) = cloud
        .create_cluster_running("extension-refusals", POSTGRESQL, true)
        .await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members["database"] = json!(DATABASE);
        members
    };

    // (case, the statement, the refusal PostgreSQL words it with)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a name no control file carries",
            "CREATE EXTENSION not_an_extension",
            "ERROR: extension \"not_an_extension\" is not available; SQLState: 0A000",
        ),
        (
            "an extension whose requirement is not installed",
            "CREATE EXTENSION aws_s3",
            "ERROR: required extension \"aws_commons\" is not installed; SQLState: 42704",
        ),
        (
            "a drop of an extension the database does not have",
            "DROP EXTENSION hstore",
            "ERROR: extension \"hstore\" does not exist; SQLState: 42704",
        ),
    ];
    for (case, statement, refusal) in rows {
        let (status, refused) = cloud.execute(call(json!({"sql": statement}))).await;
        assert_eq!(
            (status, message(&refused)),
            (400, *refusal),
            "case {case:?}: expected the engine's own refusal, got {refused}"
        );
    }

    // `CASCADE` installs the requirements first, so both are in the catalog afterwards. The
    // option is written after the `WITH` that introduces the options of a create
    // (`CREATE EXTENSION name [ WITH ] [ SCHEMA s ] [ VERSION v ] [ CASCADE ]`).
    let (status, cascaded) = cloud
        .execute(call(json!({"sql": "CREATE EXTENSION aws_s3 WITH CASCADE"})))
        .await;
    assert_eq!(
        status, 200,
        "case \"a cascading install\": expected it served, got {cascaded}"
    );
    let read = cloud
        .run(call(json!({
            "sql": "SELECT extname FROM pg_extension ORDER BY extname",
        })))
        .await;
    let installed: Vec<&str> = read["records"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .filter_map(|row| row[0]["stringValue"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        installed,
        vec!["aws_commons", "aws_s3"],
        "case \"a cascading install\": expected the requirement installed with it, got {read}"
    );

    // ... and the requirement cannot be dropped on its own while the extension needing it is
    // installed.
    let (status, refused) = cloud
        .execute(call(json!({"sql": "DROP EXTENSION aws_commons"})))
        .await;
    assert_eq!(
        (status, message(&refused)),
        (
            400,
            "ERROR: cannot drop extension aws_commons because other objects depend on it; \
             Hint: Use DROP ... CASCADE to drop the dependent objects too.; SQLState: 2BP01"
        ),
        "case \"a requirement another extension needs\": expected the refusal, got {refused}"
    );
}
