// SPDX-License-Identifier: CC0-1.0

//! The databases a Redshift Serverless WORKGROUP holds from the moment it
//! exists, driven over the wire against the Data API mounted beside the two
//! Redshift control planes that own the warehouses.
//!
//! The rule under test: a serverless workgroup serves, beside the database its
//! namespace was created with, the databases every workgroup has — the AWS Glue
//! Data Catalog, which Amazon Redshift exposes as a database named
//! `awsdatacatalog`, and `dev`, Redshift's own first database. All of them are
//! databases of the warehouse before any statement has run on it, so
//! `ListDatabases` names them in name order and a connection resolves through
//! each of them, while a name the warehouse holds no database of is still
//! refused.
//!
//! The rows differ in the database the namespace was created with — a name of
//! its own, a second such name, the one the owning service names when the create
//! names none, and the name `dev` itself, where the two coincide and the
//! catalogue still names it once — and in the FORM the request names the
//! workgroup in (its name, its ARN).

use serde_json::{json, Value};

use super::emulator::{error_code, list, Warehouses};

/// The databases every Redshift Serverless workgroup serves beside the one its
/// namespace was created with.
const WORKGROUP_OWN_DATABASES: [&str; 2] = ["awsdatacatalog", "dev"];

/// The `Databases` a response reports, as plain strings.
fn reported(response: &Value) -> Vec<String> {
    list(response, "Databases")
        .iter()
        .map(|database| database.as_str().unwrap_or_default().to_string())
        .collect()
}

/// A request about `target`, connecting through `database`.
fn connect(target: &Value, database: &str) -> Value {
    let mut request = target.clone();
    request["Database"] = json!(database);
    request["DbUser"] = json!("awsuser");
    request
}

/// The databases a workgroup created with `provisioned` must report, in name
/// order and each name once.
fn catalogue(provisioned: &str) -> Vec<String> {
    let mut names: Vec<String> = WORKGROUP_OWN_DATABASES
        .iter()
        .map(|database| (*database).to_string())
        .collect();
    names.push(provisioned.to_string());
    names.sort();
    names.dedup();
    names
}

/// A serverless workgroup lists the Data Catalog database and Redshift's own
/// first database beside the one its namespace was created with, and every one of
/// them can be connected through before any statement has run.
#[tokio::test]
async fn a_workgroup_holds_the_data_catalog_and_the_first_database() {
    let warehouses = Warehouses::new();

    // Each row is a workgroup, the form a request names it in, and the database
    // its namespace was created with.
    let mut rows: Vec<(&str, Value, String)> = Vec::new();
    warehouses
        .create_workgroup_with_database("catalog-named", Some("warehouse"))
        .await;
    rows.push((
        "a namespace created with a database of its own",
        json!({"WorkgroupName": "catalog-named"}),
        "warehouse".to_string(),
    ));

    let arn = warehouses
        .create_workgroup_with_database("catalog-by-arn", Some("reporting"))
        .await;
    rows.push((
        "the same kind of workgroup named by its ARN",
        json!({"WorkgroupName": arn}),
        "reporting".to_string(),
    ));

    warehouses
        .create_workgroup_with_database("catalog-defaulted", None)
        .await;
    rows.push((
        "a namespace that left its first database to the service",
        json!({"WorkgroupName": "catalog-defaulted"}),
        "dev".to_string(),
    ));

    warehouses
        .create_workgroup_with_database("catalog-named-dev", Some("dev"))
        .await;
    rows.push((
        "a namespace created with the first database's own name",
        json!({"WorkgroupName": "catalog-named-dev"}),
        "dev".to_string(),
    ));

    for (label, target, provisioned) in &rows {
        let expected = catalogue(provisioned);
        let response = warehouses
            .data_ok("ListDatabases", &connect(target, provisioned))
            .await;
        assert_eq!(
            reported(&response),
            expected,
            "case {label:?}: expected {expected:?} in name order, each once, got {response}"
        );

        // Each of them is a database the warehouse really holds, so a request
        // connecting THROUGH it resolves rather than being refused.
        for database in &expected {
            let through = warehouses
                .data_ok("ListDatabases", &connect(target, database))
                .await;
            assert_eq!(
                reported(&through),
                expected,
                "case {label:?}: connecting through {database:?} reads the same catalogue, got \
                 {through}"
            );
        }

        // And a name the warehouse holds no database of is still the backend's
        // own fatal line, so the catalogue decides what exists.
        let (status, refused) = warehouses
            .data("ListDatabases", &connect(target, "no-such-database"))
            .await;
        assert_eq!(
            status, 400,
            "case {label:?}: a database the warehouse does not hold cannot be connected to, got \
             {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {label:?}: expected ValidationException, got {refused}"
        );
    }
}

/// A statement runs on the Data Catalog database and on the first database as it
/// does on any other database of the workgroup, and neither read nor statement
/// adds a database to the warehouse.
#[tokio::test]
async fn the_workgroups_own_databases_are_databases_statements_run_on() {
    let warehouses = Warehouses::new();
    warehouses
        .create_workgroup_with_database("catalog-statements", Some("warehouse"))
        .await;
    let target = json!({"WorkgroupName": "catalog-statements"});
    let expected = catalogue("warehouse");

    for database in &expected {
        let mut request = connect(&target, database);
        request["Sql"] = json!("SELECT 1 AS n");
        request["WaitTimeSeconds"] = json!(30);
        let submitted = warehouses.data_ok("ExecuteStatement", &request).await;
        assert_eq!(
            submitted["Status"], "FINISHED",
            "a statement on {database:?} must finish, got {submitted}"
        );
        assert_eq!(
            submitted["Database"], json!(database),
            "the record must report the database the statement ran on, got {submitted}"
        );
    }

    let response = warehouses
        .data_ok("ListDatabases", &connect(&target, "warehouse"))
        .await;
    assert_eq!(
        reported(&response),
        expected,
        "running statements on the warehouse's own databases adds none, got {response}"
    );
}
